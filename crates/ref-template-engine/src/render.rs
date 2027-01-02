//! Template rendering: evaluates the AST produced by `engine.rs` against a
//! context, with Jinja-compatible semantics for the recovered templates.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::engine::{
    bounded_echo, is_invisible, parse_template, BinOp, Expr, MacroTable, Node, UnOp,
};
use crate::value::Value;

pub struct Renderer {
    templates_dir: PathBuf,
    parsed: HashMap<String, Rc<Vec<Node>>>,
    macro_tables: HashMap<String, Rc<MacroTable>>,
}

type Frame = HashMap<String, Value>;
type MacroBinding = (String, Vec<(String, Option<Expr>)>, Vec<Node>);

struct Ctx {
    frames: Vec<Frame>,
    /// Macro bindings visible at the current point: name -> (home template, def)
    macros: HashMap<String, MacroBinding>,
    /// Wave60: work budget — rendered-output cap alone left nested
    /// empty loops and macro call chains unbounded (CPU/stack).
    steps: u64,
    macro_depth: u32,
}

const MAX_RENDER_STEPS: u64 = 1_000_000;
const MAX_MACRO_DEPTH: u32 = 128;

impl Ctx {
    fn step(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > MAX_RENDER_STEPS {
            return Err(format!("render step budget {MAX_RENDER_STEPS} exceeded"));
        }
        Ok(())
    }
}

impl Renderer {
    pub fn new(templates_dir: &Path) -> Renderer {
        Renderer {
            templates_dir: templates_dir.to_path_buf(),
            parsed: HashMap::new(),
            macro_tables: HashMap::new(),
        }
    }

    fn load(&mut self, rel_path: &str) -> Result<Rc<Vec<Node>>, String> {
        if let Some(n) = self.parsed.get(rel_path) {
            return Ok(n.clone());
        }
        // Wave29: rel_path was joined unchecked — "../secret.txt",
        // absolute paths, and symlinks escaping templates_dir all read
        // arbitrary files. Require a plain relative path whose canonical
        // target stays inside the canonical templates dir; cap size.
        let rel = Path::new(rel_path);
        // Wave165: non-canonical spellings (a//t, a/./t, trailing
        // slash) loaded as distinct cache entries for one file.
        let shape_ok = !rel_path.is_empty()
            && rel_path.len() <= 4096
            && !rel_path.contains('\\')
            && rel_path
                .split('/')
                .all(|c| !c.is_empty() && c != "." && c != "..")
            && rel
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !shape_ok {
            return Err(format!(
                "template path {} must be canonical relative, no ..",
                bounded_echo(rel_path)
            ));
        }
        let base = self.templates_dir.canonicalize().map_err(|e| {
            format!(
                "templates_dir {}: {}",
                bounded_echo(&self.templates_dir.display().to_string()),
                e
            )
        })?;
        let full = base
            .join(rel)
            .canonicalize()
            .map_err(|e| format!("cannot read template {}: {}", bounded_echo(rel_path), e))?;
        if !full.starts_with(&base) || full == base {
            return Err(format!(
                "template path {} escapes templates_dir",
                bounded_echo(rel_path)
            ));
        }
        let md = std::fs::metadata(&full)
            .map_err(|e| format!("cannot read template {}: {}", bounded_echo(rel_path), e))?;
        if !md.is_file() || md.len() > 1_000_000 {
            return Err(format!(
                "template {} not a regular file <= 1MB",
                bounded_echo(rel_path)
            ));
        }
        let src = std::fs::read_to_string(&full)
            .map_err(|e| format!("cannot read template {}: {}", bounded_echo(rel_path), e))?;
        let nodes = parse_template(&src)
            .map_err(|e| format!("template {}: {}", bounded_echo(rel_path), e))?;
        let rc = Rc::new(nodes);
        self.parsed.insert(rel_path.to_string(), rc.clone());
        Ok(rc)
    }

    fn macro_table(&mut self, rel_path: &str) -> Result<Rc<MacroTable>, String> {
        if let Some(t) = self.macro_tables.get(rel_path) {
            return Ok(t.clone());
        }
        let nodes = self.load(rel_path)?;
        let mut table = MacroTable::new();
        for n in nodes.iter() {
            if let Node::MacroDef { name, params, body } = n {
                // Wave60: duplicate macro definitions silently
                // overwrote earlier ones.
                if table
                    .insert(name.clone(), (params.clone(), body.clone()))
                    .is_some()
                {
                    return Err(format!(
                        "duplicate macro {} in {}",
                        bounded_echo(name),
                        bounded_echo(rel_path)
                    ));
                }
            }
        }
        let rc = Rc::new(table);
        self.macro_tables.insert(rel_path.to_string(), rc.clone());
        Ok(rc)
    }

    pub fn render(&mut self, rel_path: &str, context: Value) -> Result<String, String> {
        let nodes = self.load(rel_path)?;
        let mut frame = Frame::new();
        // Wave60: a non-map context silently rendered everything
        // undefined; duplicate keys silently last-won.
        match context {
            Value::Map(pairs) => {
                for (k, v) in pairs {
                    // Wave165: nested duplicate keys silently
                    // first-won and invisible keys were dead
                    // identities, unlike the top level (wave60).
                    validate_context_value(&v, 0)?;
                    if k.is_empty()
                        || k.trim() != k
                        || k.chars().count() > 4096
                        || k.chars().any(is_invisible)
                    {
                        return Err(format!("context key {} is not canonical", bounded_echo(&k)));
                    }
                    if frame.insert(k.clone(), v).is_some() {
                        return Err(format!("duplicate context key {}", bounded_echo(&k)));
                    }
                }
            }
            other => return Err(format!("context must be a map, got {}", other.type_name())),
        }
        let mut ctx = Ctx {
            frames: vec![frame],
            macros: HashMap::new(),
            steps: 0,
            macro_depth: 0,
        };
        // Bind this template's own macros.
        let table = self.macro_table(rel_path)?;
        for (name, (params, body)) in table.iter() {
            ctx.macros.insert(
                name.clone(),
                (rel_path.to_string(), params.clone(), body.clone()),
            );
        }
        let mut out = String::new();
        self.render_nodes(&nodes, &mut ctx, &mut out)?;
        Ok(out)
    }

    fn render_nodes(
        &mut self,
        nodes: &[Node],
        ctx: &mut Ctx,
        out: &mut String,
    ) -> Result<(), String> {
        for node in nodes {
            ctx.step()?;
            // Wave29: rendered output was unbounded (loop amplification).
            if out.len() > 1_000_000 {
                return Err("rendered output exceeds 1000000 bytes".to_string());
            }
            match node {
                Node::Text(t) => out.push_str(t),
                Node::Output(e) => {
                    let v = self.eval(e, ctx)?;
                    out.push_str(&v.render());
                }
                Node::If {
                    branches,
                    else_body,
                } => {
                    let mut done = false;
                    for (cond, body) in branches {
                        if self.eval(cond, ctx)?.truthy() {
                            self.render_nodes(body, ctx, out)?;
                            done = true;
                            break;
                        }
                    }
                    if !done {
                        if let Some(body) = else_body {
                            self.render_nodes(body, ctx, out)?;
                        }
                    }
                }
                Node::For {
                    targets,
                    iter,
                    body,
                } => {
                    // Wave60: Jinja iterates string characters;
                    // non-iterables silently rendered empty and
                    // tuple-unpack arity mismatches silently
                    // dropped/left-unbound targets. Undefined
                    // stays empty (Jinja default Undefined).
                    let items = match self.eval(iter, ctx)? {
                        Value::List(l) => l,
                        Value::Map(m) => m
                            .into_iter()
                            .map(|(k, v)| Value::List(vec![Value::Str(k), v]))
                            .collect(),
                        Value::Str(text) => {
                            text.chars().map(|c| Value::Str(c.to_string())).collect()
                        }
                        Value::Undefined => Vec::new(),
                        other => {
                            return Err(format!("for loop over non-iterable {}", other.type_name()))
                        }
                    };
                    let len = items.len();
                    for (idx, item) in items.into_iter().enumerate() {
                        ctx.step()?;
                        let mut frame = Frame::new();
                        if targets.len() == 1 {
                            frame.insert(targets[0].clone(), item);
                        } else {
                            match &item {
                                Value::List(parts) if parts.len() == targets.len() => {
                                    for (t, p) in targets.iter().zip(parts.iter()) {
                                        frame.insert(t.clone(), p.clone());
                                    }
                                }
                                Value::List(parts) => {
                                    return Err(format!(
                                        "tuple unpack arity: {} targets, {} values",
                                        targets.len(),
                                        parts.len()
                                    ))
                                }
                                other => {
                                    return Err(format!(
                                        "tuple unpack of non-list {}",
                                        other.type_name()
                                    ))
                                }
                            }
                        }
                        let loop_val = crate::vmap![
                            "index" => Value::Int(idx as i64 + 1),
                            "index0" => Value::Int(idx as i64),
                            "first" => Value::Bool(idx == 0),
                            "last" => Value::Bool(idx + 1 == len),
                            "length" => Value::Int(len as i64),
                        ];
                        frame.insert("loop".to_string(), loop_val);
                        ctx.frames.push(frame);
                        let r = self.render_nodes(body, ctx, out);
                        ctx.frames.pop();
                        r?;
                    }
                }
                Node::Set { name, attr, expr } => {
                    let v = self.eval(expr, ctx)?;
                    match attr {
                        None => {
                            if let Some(top) = ctx.frames.last_mut() {
                                top.insert(name.clone(), v);
                            }
                        }
                        Some(attr) => {
                            // Mutate the named map in whichever frame holds it
                            // (namespace semantics: shared across scopes).
                            let mut found = false;
                            for frame in ctx.frames.iter_mut().rev() {
                                if let Some(slot) = frame.get_mut(name) {
                                    if let Value::Map(_) = slot {
                                        slot.set_key(attr, v.clone());
                                        found = true;
                                        break;
                                    }
                                }
                            }
                            if !found {
                                return Err(format!(
                                    "set {}.{}: no such namespace",
                                    bounded_echo(name),
                                    bounded_echo(attr)
                                ));
                            }
                        }
                    }
                }
                Node::MacroDef { .. } => { /* definitions emit nothing */ }
                Node::FromImport { path, names } => {
                    let table = self.macro_table(path)?;
                    for name in names {
                        if let Some((params, body)) = table.get(name) {
                            ctx.macros
                                .insert(name.clone(), (path.clone(), params.clone(), body.clone()));
                        } else {
                            return Err(format!(
                                "macro {} not found in {}",
                                bounded_echo(name),
                                bounded_echo(path)
                            ));
                        }
                    }
                }
            }
            // Wave128: cap was checked at node start only, so a
            // single huge final output returned Ok.
            if out.len() > 1_000_000 {
                return Err("rendered output exceeds 1000000 bytes".to_string());
            }
        }
        Ok(())
    }

    fn lookup(&self, ctx: &Ctx, name: &str) -> Value {
        for frame in ctx.frames.iter().rev() {
            if let Some(v) = frame.get(name) {
                return v.clone();
            }
        }
        Value::Undefined
    }

    fn eval(&mut self, expr: &Expr, ctx: &mut Ctx) -> Result<Value, String> {
        ctx.step()?;
        match expr {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Name(n) => Ok(self.lookup(ctx, n)),
            Expr::Attr(base, name) => {
                let b = self.eval(base, ctx)?;
                Ok(attr_of(&b, name))
            }
            Expr::Index(base, idx) => {
                let b = self.eval(base, ctx)?;
                let i = self.eval(idx, ctx)?;
                index_of(&b, &i)
            }
            Expr::Slice(base, lo, hi) => {
                // Wave165: non-integer bounds silently coerced
                // (floats truncated, strings/undefined became 0).
                let b = self.eval(base, ctx)?;
                let mut bound = |e: &Expr, ctx: &mut Ctx| -> Result<Option<i64>, String> {
                    match self.eval(e, ctx)? {
                        Value::Int(i) => Ok(Some(i)),
                        other => Err(format!(
                            "slice bound must be integer, got {}",
                            other.type_name()
                        )),
                    }
                };
                let lo = match lo {
                    Some(e) => bound(e, ctx)?,
                    None => None,
                };
                let hi = match hi {
                    Some(e) => bound(e, ctx)?,
                    None => None,
                };
                slice_of(&b, lo, hi)
            }
            Expr::ListLit(items) => {
                let mut out = Vec::new();
                for e in items {
                    out.push(self.eval(e, ctx)?);
                }
                Ok(Value::List(out))
            }
            Expr::DictLit(pairs) => {
                // Wave128: duplicate keys were kept and lookup
                // took the first; Python/Jinja keep the last
                // value at the first position.
                let mut out: Vec<(String, Value)> = Vec::new();
                for (k, v) in pairs {
                    let key = self.eval(k, ctx)?.render();
                    let val = self.eval(v, ctx)?;
                    if let Some(slot) = out.iter_mut().find(|(ek, _)| *ek == key) {
                        slot.1 = val;
                    } else {
                        out.push((key, val));
                    }
                }
                Ok(Value::Map(out))
            }
            Expr::Unary(UnOp::Not, e) => {
                let v = self.eval(e, ctx)?;
                Ok(Value::Bool(!v.truthy()))
            }
            Expr::Unary(UnOp::Neg, e) => {
                let v = self.eval(e, ctx)?;
                match v {
                    // Wave60: -i64::MIN panicked (debug) / wrapped.
                    Value::Int(i) => i
                        .checked_neg()
                        .map(Value::Int)
                        .ok_or_else(|| "integer negation overflow".to_string()),
                    Value::Float(f) => Ok(Value::Float(-f)),
                    _ => Ok(Value::Undefined),
                }
            }
            Expr::Ternary(val, cond, els) => {
                if self.eval(cond, ctx)?.truthy() {
                    self.eval(val, ctx)
                } else if let Some(e) = els {
                    self.eval(e, ctx)
                } else {
                    Ok(Value::Undefined)
                }
            }
            Expr::IsDefined(inner, negated) => {
                let v = self.eval(inner, ctx)?;
                Ok(Value::Bool(v.is_defined() != *negated))
            }
            Expr::BinOp(l, op, r) => self.eval_binop(l, *op, r, ctx),
            Expr::Filter(base, fname, args) => {
                let b = self.eval(base, ctx)?;
                let mut argv = Vec::new();
                for a in args {
                    argv.push(self.eval(a, ctx)?);
                }
                apply_filter(&b, fname, &argv)
            }
            Expr::Method(base, name, args) => {
                let b = self.eval(base, ctx)?;
                let mut argv = Vec::new();
                for a in args {
                    argv.push(self.eval(a, ctx)?);
                }
                apply_method(&b, name, &argv)
            }
            Expr::Call(callee, args, kwargs) => {
                // namespace(...) builtin
                if let Expr::Name(n) = &**callee {
                    if n == "namespace" {
                        if !args.is_empty() {
                            return Err("namespace() takes keyword arguments only".into());
                        }
                        let mut pairs: Vec<(String, Value)> = Vec::new();
                        for (k, v) in kwargs {
                            if pairs.iter().any(|(pk, _)| pk == k) {
                                return Err(format!("duplicate namespace key {}", bounded_echo(k)));
                            }
                            pairs.push((k.clone(), self.eval(v, ctx)?));
                        }
                        return Ok(Value::Map(pairs));
                    }
                    // Macro call
                    if let Some((_, params, body)) = ctx.macros.get(n).cloned() {
                        // Wave60: macro call chains/recursion had no
                        // depth bound (stack overflow, not an error).
                        if ctx.macro_depth >= MAX_MACRO_DEPTH {
                            return Err(format!("macro call depth exceeds {MAX_MACRO_DEPTH}"));
                        }
                        ctx.step()?;
                        // Wave94: extra positional and unknown/duplicate
                        // keyword arguments were silently dropped.
                        if args.len() > params.len() {
                            return Err(format!(
                                "macro {} takes {} arguments, got {}",
                                bounded_echo(n),
                                params.len(),
                                args.len()
                            ));
                        }
                        for (k, _) in kwargs {
                            let pos = params.iter().position(|(p, _)| p == k);
                            match pos {
                                None => {
                                    return Err(format!(
                                        "macro {} has no parameter {}",
                                        bounded_echo(n),
                                        bounded_echo(k)
                                    ))
                                }
                                Some(i) if i < args.len() => {
                                    return Err(format!(
                                        "macro {} argument {} given twice",
                                        bounded_echo(n),
                                        bounded_echo(k)
                                    ))
                                }
                                _ => {}
                            }
                            if kwargs.iter().filter(|(kk, _)| kk == k).count() > 1 {
                                return Err(format!(
                                    "macro {} argument {} given twice",
                                    bounded_echo(n),
                                    bounded_echo(k)
                                ));
                            }
                        }
                        let mut frame = Frame::new();
                        for (i, (p, default)) in params.iter().enumerate() {
                            let val = if i < args.len() {
                                self.eval(&args[i], ctx)?
                            } else if let Some((_, kv)) = kwargs.iter().find(|(k, _)| k == p) {
                                self.eval(kv, ctx)?
                            } else if let Some(d) = default {
                                self.eval(d, ctx)?
                            } else {
                                Value::Undefined
                            };
                            frame.insert(p.clone(), val);
                        }
                        ctx.frames.push(frame);
                        ctx.macro_depth += 1;
                        let mut out = String::new();
                        let r = self.render_nodes(&body, ctx, &mut out);
                        ctx.macro_depth -= 1;
                        ctx.frames.pop();
                        r?;
                        return Ok(Value::Str(out));
                    }
                }
                Err("only macro calls and namespace() are callable".into())
            }
        }
    }

    fn eval_binop(
        &mut self,
        l: &Expr,
        op: BinOp,
        r: &Expr,
        ctx: &mut Ctx,
    ) -> Result<Value, String> {
        match op {
            BinOp::Or => {
                let lv = self.eval(l, ctx)?;
                if lv.truthy() {
                    Ok(lv)
                } else {
                    self.eval(r, ctx)
                }
            }
            BinOp::And => {
                let lv = self.eval(l, ctx)?;
                if !lv.truthy() {
                    Ok(lv)
                } else {
                    self.eval(r, ctx)
                }
            }
            BinOp::Concat => {
                let lv = self.eval(l, ctx)?;
                let rv = self.eval(r, ctx)?;
                // Wave94: ~ concatenation was uncapped (string + was
                // capped); set-doubling reached gigabytes in-budget.
                let (a, b) = (lv.render(), rv.render());
                if a.len() + b.len() > 1_000_000 {
                    return Err("string concatenation exceeds 1000000 bytes".into());
                }
                Ok(Value::Str(format!("{a}{b}")))
            }
            BinOp::Eq | BinOp::Ne => {
                let lv = self.eval(l, ctx)?;
                let rv = self.eval(r, ctx)?;
                let eq = values_equal(&lv, &rv);
                Ok(Value::Bool(if op == BinOp::Eq { eq } else { !eq }))
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let lv = self.eval(l, ctx)?;
                let rv = self.eval(r, ctx)?;
                Ok(Value::Bool(compare(&lv, &rv, op)))
            }
            BinOp::In | BinOp::NotIn => {
                let lv = self.eval(l, ctx)?;
                let rv = self.eval(r, ctx)?;
                let found = match &rv {
                    Value::List(items) => items.iter().any(|x| values_equal(x, &lv)),
                    Value::Str(hay) => match &lv {
                        Value::Str(needle) => hay.contains(needle.as_str()),
                        _ => false,
                    },
                    Value::Map(pairs) => match &lv {
                        Value::Str(k) => pairs.iter().any(|(pk, _)| pk == k),
                        _ => false,
                    },
                    _ => false,
                };
                Ok(Value::Bool(if op == BinOp::In { found } else { !found }))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::FloorDiv | BinOp::Mod => {
                let lv = self.eval(l, ctx)?;
                let rv = self.eval(r, ctx)?;
                arith(&lv, &rv, op)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Value operations
// ---------------------------------------------------------------------------

fn validate_context_value(v: &Value, depth: usize) -> Result<(), String> {
    if depth > 64 {
        return Err("context exceeds depth bound".to_string());
    }
    match v {
        Value::List(items) => {
            for item in items {
                validate_context_value(item, depth + 1)?;
            }
        }
        Value::Map(pairs) => {
            let mut seen = std::collections::BTreeSet::new();
            for (k, val) in pairs {
                if k.is_empty()
                    || k.trim() != k
                    || k.chars().count() > 4096
                    || k.chars().any(is_invisible)
                {
                    return Err(format!("context key {} is not canonical", bounded_echo(k)));
                }
                if !seen.insert(k.clone()) {
                    return Err(format!("duplicate context key {}", bounded_echo(k)));
                }
                validate_context_value(val, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn attr_of(base: &Value, name: &str) -> Value {
    match base {
        Value::Map(_) => base.get_key(name),
        Value::List(l) => match name {
            "length" => Value::Int(l.len() as i64),
            _ => Value::Undefined,
        },
        Value::Str(s) => match name {
            "length" => Value::Int(s.chars().count() as i64),
            _ => Value::Undefined,
        },
        _ => Value::Undefined,
    }
}

fn index_of(base: &Value, idx: &Value) -> Result<Value, String> {
    // Wave165: mistyped indexes silently became undefined.
    Ok(match (base, idx) {
        (Value::List(l), Value::Int(i)) => {
            let n = norm_index(*i, l.len());
            n.and_then(|n| l.get(n).cloned())
                .unwrap_or(Value::Undefined)
        }
        (Value::Str(s), Value::Int(i)) => {
            let chars: Vec<char> = s.chars().collect();
            let n = norm_index(*i, chars.len());
            n.map(|n| Value::Str(chars[n].to_string()))
                .unwrap_or(Value::Undefined)
        }
        (Value::Map(_), Value::Str(k)) => base.get_key(k),
        (Value::Undefined | Value::Null, _) => Value::Undefined,
        (Value::List(_) | Value::Str(_), other) => {
            return Err(format!("index must be integer, got {}", other.type_name()))
        }
        (Value::Map(_), other) => {
            return Err(format!(
                "dict index must be string, got {}",
                other.type_name()
            ))
        }
        _ => Value::Undefined,
    })
}

fn norm_index(i: i64, len: usize) -> Option<usize> {
    let n = if i < 0 { len as i64 + i } else { i };
    if n < 0 || n as usize >= len {
        None
    } else {
        Some(n as usize)
    }
}

fn slice_of(base: &Value, lo: Option<i64>, hi: Option<i64>) -> Result<Value, String> {
    fn range(len: usize, lo: Option<i64>, hi: Option<i64>) -> (usize, usize) {
        let conv = |v: Option<i64>, default: i64| -> i64 {
            match v {
                None => default,
                Some(x) if x < 0 => len as i64 + x,
                Some(x) => x,
            }
        };
        let a = conv(lo, 0).clamp(0, len as i64) as usize;
        let b = conv(hi, len as i64).clamp(0, len as i64) as usize;
        (a, b.max(a))
    }
    Ok(match base {
        Value::Str(s) => {
            let chars: Vec<char> = s.chars().collect();
            let (a, b) = range(chars.len(), lo, hi);
            Value::Str(chars[a..b].iter().collect())
        }
        Value::List(l) => {
            let (a, b) = range(l.len(), lo, hi);
            Value::List(l[a..b].to_vec())
        }
        Value::Undefined | Value::Null => Value::Undefined,
        other => return Err(format!("slice of non-sequence {}", other.type_name())),
    })
}

/// Wave94: exact integer/float comparison. Through f64,
/// 9007199254740993 == 9007199254740992.0 and i64::MAX == i64::MAX-1.
fn cmp_int_float(i: i64, f: f64) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering::*;
    if f.is_nan() {
        return None;
    }
    if f >= 9_223_372_036_854_775_808.0 {
        return Some(Less);
    }
    if f < -9_223_372_036_854_775_808.0 {
        return Some(Greater);
    }
    let trunc = f.trunc();
    match i.cmp(&(trunc as i64)) {
        Equal => {
            let frac = f - trunc;
            if frac > 0.0 {
                Some(Less)
            } else if frac < 0.0 {
                Some(Greater)
            } else {
                Some(Equal)
            }
        }
        other => Some(other),
    }
}

pub fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Float(y)) | (Value::Float(y), Value::Int(x)) => {
            cmp_int_float(*x, *y) == Some(std::cmp::Ordering::Equal)
        }
        (Value::Undefined, Value::Undefined) => true,
        (Value::Undefined, _) | (_, Value::Undefined) => false,
        _ => a == b,
    }
}

fn compare(a: &Value, b: &Value, op: BinOp) -> bool {
    let ord = match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Int(x), Value::Float(y)) => cmp_int_float(*x, *y),
        (Value::Float(x), Value::Int(y)) => cmp_int_float(*y, *x).map(|o| o.reverse()),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y),
        (Value::Str(x), Value::Str(y)) => Some(x.cmp(y)),
        _ => None,
    };
    matches!(
        (ord, op),
        (Some(std::cmp::Ordering::Less), BinOp::Lt | BinOp::Le)
            | (Some(std::cmp::Ordering::Equal), BinOp::Le | BinOp::Ge)
            | (Some(std::cmp::Ordering::Greater), BinOp::Gt | BinOp::Ge)
    )
}

fn arith(a: &Value, b: &Value, op: BinOp) -> Result<Value, String> {
    match (a, b, op) {
        (Value::Str(x), Value::Str(y), BinOp::Add) => {
            if x.len() + y.len() > 1_000_000 {
                return Err("string concatenation exceeds 1000000 bytes".into());
            }
            Ok(Value::Str(format!("{}{}", x, y)))
        }
        (Value::List(x), Value::List(y), BinOp::Add) => {
            if x.len() + y.len() > 100_000 {
                return Err("list concatenation exceeds 100000 items".into());
            }
            let mut out = x.clone();
            out.extend(y.iter().cloned());
            Ok(Value::List(out))
        }
        // Wave60: integer arithmetic went through f64 and saturated
        // silently (i64::MAX + 1 rendered as i64::MAX); division /
        // modulo by zero rendered inf/NaN. Checked i64 arithmetic,
        // zero divisors are errors (Python/Jinja semantics).
        (Value::Int(x), Value::Int(y), _) => {
            let r = match op {
                BinOp::Add => x.checked_add(*y),
                BinOp::Sub => x.checked_sub(*y),
                BinOp::Mul => x.checked_mul(*y),
                BinOp::Div => {
                    if *y == 0 {
                        return Err("division by zero".into());
                    }
                    return Ok(Value::Float(*x as f64 / *y as f64));
                }
                BinOp::FloorDiv => {
                    if *y == 0 {
                        return Err("division by zero".into());
                    }
                    // Python floor division rounds toward -inf;
                    // checked_div truncates toward zero.
                    match x.checked_div(*y) {
                        Some(q) if (x % y != 0) && ((x < &0) != (y < &0)) => q.checked_sub(1),
                        other => other,
                    }
                }
                BinOp::Mod => {
                    if *y == 0 {
                        return Err("modulo by zero".into());
                    }
                    // Python modulo takes the divisor's sign.
                    match x.checked_rem(*y) {
                        Some(r) if r != 0 && ((r < 0) != (*y < 0)) => r.checked_add(*y),
                        other => other,
                    }
                }
                _ => unreachable!(),
            };
            r.map(Value::Int)
                .ok_or_else(|| "integer arithmetic overflow".to_string())
        }
        _ => {
            let (x, y) = match (a.as_f64(), b.as_f64()) {
                (Some(x), Some(y)) => (x, y),
                _ => return Ok(Value::Undefined),
            };
            if matches!(op, BinOp::Div | BinOp::FloorDiv | BinOp::Mod) && y == 0.0 {
                return Err("division by zero".into());
            }
            let r = match op {
                BinOp::Add => x + y,
                BinOp::Sub => x - y,
                BinOp::Mul => x * y,
                BinOp::Div => x / y,
                BinOp::FloorDiv => (x / y).floor(),
                // Python modulo takes the divisor's sign (int path
                // already did; float path used Rust's remainder).
                BinOp::Mod => {
                    let r = x % y;
                    if r != 0.0 && ((r < 0.0) != (y < 0.0)) {
                        r + y
                    } else {
                        r
                    }
                }
                _ => unreachable!(),
            };
            if !r.is_finite() {
                return Err("arithmetic result is not finite".into());
            }
            Ok(Value::Float(r))
        }
    }
}
const MAX_STRING_BYTES: usize = 1_000_000;

fn capped(s: String) -> Result<Value, String> {
    if s.len() > MAX_STRING_BYTES {
        Err("string result exceeds 1000000 bytes".into())
    } else {
        Ok(Value::Str(s))
    }
}

fn capped_replace(base: &str, old: &str, new: &str, count: Option<usize>) -> Result<Value, String> {
    // Wave94: replace expansion was unbounded (10k occurrences x 1k
    // replacement). Estimate before allocating.
    let occurrences = if old.is_empty() {
        base.chars().count() + 1
    } else {
        base.matches(old).count()
    };
    let replaced = count.map_or(occurrences, |n| n.min(occurrences));
    let result_len =
        base.len() as i128 + replaced as i128 * (new.len() as i128 - old.len() as i128);
    if result_len > MAX_STRING_BYTES as i128 {
        return Err("string result exceeds 1000000 bytes".into());
    }
    Ok(Value::Str(match count {
        Some(n) => base.replacen(old, new, n),
        None => base.replace(old, new),
    }))
}

fn arg_count(
    name: &str,
    args: &[Value],
    range: std::ops::RangeInclusive<usize>,
) -> Result<(), String> {
    // Wave128: extra/missing filter and method arguments were
    // silently dropped or defaulted.
    if range.contains(&args.len()) {
        Ok(())
    } else {
        Err(format!(
            "{name} takes {}..={} arguments, got {}",
            range.start(),
            range.end(),
            args.len()
        ))
    }
}

fn replace_count(args: &[Value]) -> Result<Option<usize>, String> {
    match args.get(2) {
        None => Ok(None),
        Some(Value::Int(n)) if *n >= 0 => Ok(Some(*n as usize)),
        Some(_) => Err("replace count must be a non-negative integer".into()),
    }
}

fn apply_filter(base: &Value, name: &str, args: &[Value]) -> Result<Value, String> {
    match name {
        "length" => {
            arg_count("length filter", args, 0..=0)?;
            Ok(Value::Int(match base {
                Value::Str(s) => s.chars().count() as i64,
                Value::List(l) => l.len() as i64,
                Value::Map(m) => m.len() as i64,
                _ => 0,
            }))
        }
        "join" => {
            arg_count("join filter", args, 0..=1)?;
            let sep = args.first().map(|v| v.render()).unwrap_or_default();
            match base {
                Value::List(items) => {
                    // Wave94: join expansion was unbounded.
                    let parts: Vec<String> = items.iter().map(|v| v.render()).collect();
                    let total: usize = parts.iter().map(|p| p.len()).sum::<usize>()
                        + sep.len() * parts.len().saturating_sub(1);
                    if total > MAX_STRING_BYTES {
                        return Err("string result exceeds 1000000 bytes".into());
                    }
                    Ok(Value::Str(parts.join(&sep)))
                }
                _ => Ok(Value::Str(String::new())),
            }
        }
        "replace" => {
            arg_count("replace filter", args, 2..=3)?;
            capped_replace(
                &base.render(),
                &args[0].render(),
                &args[1].render(),
                replace_count(args)?,
            )
        }
        "upper" => {
            arg_count("upper filter", args, 0..=0)?;
            capped(base.render().to_uppercase())
        }
        "lower" => {
            arg_count("lower filter", args, 0..=0)?;
            capped(base.render().to_lowercase())
        }
        "title" => {
            arg_count("title filter", args, 0..=0)?;
            capped(py_title(&base.render()))
        }
        "trim" => {
            arg_count("trim filter", args, 0..=0)?;
            Ok(Value::Str(base.render().trim().to_string()))
        }
        "default" => {
            arg_count("default filter", args, 1..=2)?;
            let boolean = match args.get(1) {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err("default boolean argument must be bool".into()),
            };
            if matches!(base, Value::Undefined) || (boolean && !base.truthy()) {
                Ok(args[0].clone())
            } else {
                Ok(base.clone())
            }
        }
        other => Err(format!("unsupported filter: {}", bounded_echo(other))),
    }
}

fn apply_method(base: &Value, name: &str, args: &[Value]) -> Result<Value, String> {
    match name {
        "get" => {
            arg_count("get method", args, 1..=2)?;
            let key = args[0].render();
            let v = base.get_key(&key);
            if v.is_defined() {
                Ok(v)
            } else {
                Ok(args.get(1).cloned().unwrap_or(Value::Undefined))
            }
        }
        "items" => {
            arg_count("items method", args, 0..=0)?;
            match base {
                Value::Map(pairs) => Ok(Value::List(
                    pairs
                        .iter()
                        .map(|(k, v)| Value::List(vec![Value::Str(k.clone()), v.clone()]))
                        .collect(),
                )),
                _ => Ok(Value::List(Vec::new())),
            }
        }
        "keys" => {
            arg_count("keys method", args, 0..=0)?;
            match base {
                Value::Map(pairs) => Ok(Value::List(
                    pairs.iter().map(|(k, _)| Value::Str(k.clone())).collect(),
                )),
                _ => Ok(Value::List(Vec::new())),
            }
        }
        "replace" => {
            arg_count("replace method", args, 2..=3)?;
            capped_replace(
                &base.render(),
                &args[0].render(),
                &args[1].render(),
                replace_count(args)?,
            )
        }
        "strip" => {
            // Wave128: strip(chars) ignored its argument.
            arg_count("strip method", args, 0..=1)?;
            let text = base.render();
            Ok(Value::Str(match args.first() {
                None => text.trim().to_string(),
                Some(chars) => {
                    let chars = chars.render();
                    text.trim_matches(|c| chars.contains(c)).to_string()
                }
            }))
        }
        "upper" => {
            arg_count("upper method", args, 0..=0)?;
            capped(base.render().to_uppercase())
        }
        "lower" => {
            arg_count("lower method", args, 0..=0)?;
            capped(base.render().to_lowercase())
        }
        other => Err(format!("unsupported method: {}", bounded_echo(other))),
    }
}

/// Python `str.title()`: capitalise the first letter of each word
/// (words are separated by non-alphabetic characters), lowercase the rest.
fn py_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_alpha = false;
    for c in s.chars() {
        if c.is_alphabetic() {
            if prev_alpha {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            prev_alpha = true;
        } else {
            out.push(c);
            prev_alpha = false;
        }
    }
    out
}
