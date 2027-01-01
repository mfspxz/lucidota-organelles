//! ref-clifford-voronoi (codon `cl`) — exact port of
//! remote-migrations/diogenes/ALGOS/distilled/clifford_voronoi.py
//! (batch8 lane Z). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}
/// Wave148: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — unknown op/field echoes were bare (no echo at all);
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave148: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    field_at(input, key, key)
}
fn field_at<'a>(input: &'a Value, key: &str, path: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{path}: missing required field")))
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_at(input, allowed, "input")
}
fn check_fields_at(input: &Value, allowed: &[&str], path: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{path} must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion: integers beyond
    // 2^53 would silently round through as_f64.
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
        return Some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
        return Some(i as f64);
    }
    v.as_f64()
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact(v)
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} must be a finite number, got {}", shape(v))))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
fn point_at(v: &Value, path: &str) -> Result<(f64, f64), OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{path} must be [x, y], got {}", shape(v))))?;
    if a.len() != 2 {
        return Err(err(format!("{path} must be [x, y]")));
    }
    let coord = |i: usize| {
        exact(&a[i]).filter(|f| f.is_finite()).ok_or_else(|| {
            err(format!(
                "{path}[{i}] must be a finite number, got {}",
                shape(&a[i])
            ))
        })
    };
    Ok((coord(0)?, coord(1)?))
}

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// Multivector over Cl(n,0): components keyed by sorted blade indices.
// JSON shape: {"n": N, "components": [[[idx,...], coef], ...]} sorted.
use std::collections::BTreeMap;
type Mv = BTreeMap<Vec<i64>, f64>;
fn blade_sign(indices: &[i64]) -> (Vec<i64>, i64) {
    // Cl(n,0) basis-blade product: sign = (-1)^inversions, blade =
    // indices occurring an odd number of times (e_i^2 = +1 cancels
    // pairs). The previous bubble-pass version left non-adjacent
    // duplicates uncancelled (e12*e12 gave -e1, not -1), which also
    // made rotate's norm 0 and rotate always identity (wave7).
    let mut inversions = 0usize;
    for i in 0..indices.len() {
        for j in i + 1..indices.len() {
            if indices[i] > indices[j] {
                inversions += 1;
            }
        }
    }
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    for &idx in indices {
        *counts.entry(idx).or_insert(0) += 1;
    }
    let blade: Vec<i64> = counts
        .into_iter()
        .filter(|(_, c)| c % 2 == 1)
        .map(|(idx, _)| idx)
        .collect();
    (blade, if inversions.is_multiple_of(2) { 1 } else { -1 })
}
fn mv_clean(m: Mv) -> Mv {
    // Wave148: absolute 1e-15 threshold dropped genuine tiny
    // components (1e-16 e1 * 1e16 e1 gave 0, tiny points/seeds/rotate
    // collapsed, near-parallel plane vanished); only exact zeros go.
    m.into_iter().filter(|(_, v)| *v != 0.0).collect()
}
fn mv_parse(v: &Value, path: &str) -> Result<(Mv, i64), OrganelleError> {
    check_fields_at(v, &["n", "components"], path)?;
    let n_v = field_at(v, "n", &format!("{path}.n"))?;
    let n = n_v
        .as_i64()
        .filter(|n| (1..=1024).contains(n))
        .ok_or_else(|| {
            err(format!(
                "{path}.n must be an integer 1..=1024, got {}",
                shape(n_v)
            ))
        })?;
    let comps_v = field_at(v, "components", &format!("{path}.components"))?;
    let comps = comps_v.as_array().ok_or_else(|| {
        err(format!(
            "{path}.components must be an array, got {}",
            shape(comps_v)
        ))
    })?;
    if comps.len() > 100_000 {
        return Err(err(format!("{path}.components exceeds 100000 entries")));
    }
    let mut m = Mv::new();
    // Wave111: duplicate check consulted only kept components, so a
    // tiny-coef first component let the same blade in twice.
    let mut seen_blades = std::collections::BTreeSet::new();
    for (i, pair) in comps.iter().enumerate() {
        let pair = pair.as_array().filter(|p| p.len() == 2).ok_or_else(|| {
            err(format!(
                "{path}.components[{i}] must be [blade, coef], got {}",
                shape(pair)
            ))
        })?;
        let blade_arr = pair[0].as_array().ok_or_else(|| {
            err(format!(
                "{path}.components[{i}][0] must be an array, got {}",
                shape(&pair[0])
            ))
        })?;
        if blade_arr.len() as i64 > n {
            return Err(err("blade length exceeds n"));
        }
        let blade: Vec<i64> = blade_arr
            .iter()
            .enumerate()
            .map(|(j, x)| {
                x.as_i64().ok_or_else(|| {
                    err(format!(
                        "{path}.components[{i}][0][{j}] must be an integer, got {}",
                        shape(x)
                    ))
                })
            })
            .collect::<Result<_, _>>()?;
        // Blade identity: indices in 1..=n, strictly increasing
        // (unsorted/duplicate/out-of-range blades were silently kept).
        if blade.iter().any(|i| *i < 1 || *i > n) || blade.windows(2).any(|w| w[1] <= w[0]) {
            return Err(err("blade indices must be strictly increasing in 1..=n"));
        }
        let coef = exact(&pair[1]).filter(|c| c.is_finite()).ok_or_else(|| {
            err(format!(
                "{path}.components[{i}][1] must be a finite number, got {}",
                shape(&pair[1])
            ))
        })?;
        if !seen_blades.insert(blade.clone()) {
            return Err(err("duplicate blade in components"));
        }
        if coef != 0.0 {
            m.insert(blade, coef);
        }
    }
    Ok((m, n))
}
fn mv_finite(m: &Mv, what: &str) -> Result<(), OrganelleError> {
    if m.values().any(|c| !c.is_finite()) {
        return Err(err(format!("{what} not finite")));
    }
    Ok(())
}
fn mv_json(m: &Mv, n: i64) -> Value {
    serde_json::json!({"n": n, "components":
        m.iter().map(|(b, c)| serde_json::json!([b, nz(*c)])).collect::<Vec<_>>()})
}
fn mv_add(a: &Mv, b: &Mv) -> Mv {
    let mut r = a.clone();
    for (k, v) in b {
        *r.entry(k.clone()).or_insert(0.0) += v;
    }
    mv_clean(r)
}
fn mv_neg(a: &Mv) -> Mv {
    a.iter().map(|(k, v)| (k.clone(), -v)).collect()
}
fn mv_scale(a: &Mv, s: f64) -> Mv {
    mv_clean(a.iter().map(|(k, v)| (k.clone(), v * s)).collect())
}
fn mv_mul(a: &Mv, b: &Mv) -> Mv {
    // Wave148: per-blade Neumaier compensation; plain accumulation
    // lost cancelling terms (scalar 1 + 1e16 - 1e16 gave 0).
    let mut acc: BTreeMap<Vec<i64>, (f64, f64)> = BTreeMap::new();
    for (ba, ca) in a {
        for (bb, cb) in b {
            let combined: Vec<i64> = ba.iter().chain(bb).copied().collect();
            let (lst, sign) = blade_sign(&combined);
            // Python returns frozenset(lst): duplicate indices collapse.
            let blade: Vec<i64> = lst
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let term = sign as f64 * ca * cb;
            let (sum, comp) = acc.entry(blade).or_insert((0.0, 0.0));
            let new = *sum + term;
            if sum.abs() >= term.abs() {
                *comp += (*sum - new) + term;
            } else {
                *comp += (term - new) + *sum;
            }
            *sum = new;
        }
    }
    mv_clean(
        acc.into_iter()
            .map(|(blade, (sum, comp))| (blade, sum + comp))
            .collect(),
    )
}
fn mv_inner(a: &Mv, b: &Mv) -> Mv {
    mv_scale(&mv_add(&mv_mul(a, b), &mv_mul(b, a)), 0.5)
}
fn mv_outer(a: &Mv, b: &Mv) -> Mv {
    mv_scale(&mv_add(&mv_mul(a, b), &mv_neg(&mv_mul(b, a))), 0.5)
}
fn mv_reverse(a: &Mv) -> Mv {
    a.iter()
        .map(|(k, v)| {
            (
                k.clone(),
                if matches!(k.len() % 4, 2 | 3) { -v } else { *v },
            )
        })
        .collect()
}
fn mv_grade(a: &Mv, k: usize) -> Mv {
    a.iter()
        .filter(|(b, _)| b.len() == k)
        .map(|(b, v)| (b.clone(), *v))
        .collect()
}
fn mv_scalar(a: &Mv) -> f64 {
    a.get(&Vec::new()).copied().unwrap_or(0.0)
}

fn point_mv(p: (f64, f64)) -> Mv {
    mv_clean([(vec![1], p.0), (vec![2], p.1)].into_iter().collect())
}
fn mv_point(m: &Mv) -> (f64, f64) {
    (
        m.get(&vec![1]).copied().unwrap_or(0.0),
        m.get(&vec![2]).copied().unwrap_or(0.0),
    )
}
fn mv_distance(a: &Mv, b: &Mv) -> f64 {
    // hypot is scaled: diff^2 overflowed to inf for a finite 1e308
    // distance, and two overflowed distances tied to the first seed.
    let (ax, ay) = mv_point(a);
    let (bx, by) = mv_point(b);
    (ax - bx).hypot(ay - by)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "product" => &["a", "b", "grade"],
        "distance" => &["point", "seeds"],
        "partition" => &["points", "seeds"],
        "rotate" => &["v", "target", "angle"],
        _ => {
            return Err(OrganelleError::new(
                "not_found",
                format!("unknown op {}", echo(op)),
            ))
        }
    };
    check_fields(input, allowed)?;
    match op {
        "product" => {
            // Optional first: mistyped grade was masked by malformed a/b.
            let k = match input.get("grade") {
                None => 1,
                Some(g) => g.as_u64().filter(|g| *g <= 1024).ok_or_else(|| {
                    err(format!(
                        "grade must be an integer in 0..=1024, got {}",
                        shape(g)
                    ))
                })? as usize,
            };
            let (a, na) = mv_parse(field(input, "a")?, "a")?;
            let (b, nb) = mv_parse(field(input, "b")?, "b")?;
            let n = na.max(nb);
            if a.len().saturating_mul(b.len()) > 10_000_000 {
                return Err(err("product work exceeds cap"));
            }
            let geometric = mv_mul(&a, &b);
            let inner = mv_inner(&a, &b);
            let outer = mv_outer(&a, &b);
            mv_finite(&geometric, "geometric")?;
            mv_finite(&inner, "inner")?;
            mv_finite(&outer, "outer")?;
            Ok(serde_json::json!({
                "geometric": mv_json(&geometric, n),
                "inner": mv_json(&inner, n),
                "outer": mv_json(&outer, n),
                "reverse_a": mv_json(&mv_reverse(&a), na),
                "grade_a": mv_json(&mv_grade(&a, k), na),
                "scalar_a": nz(mv_scalar(&a))}))
        }
        "distance" => {
            let p = point_mv(point_at(field(input, "point")?, "point")?);
            // Borrowed shape cap before converting any seed.
            let seeds_v = field(input, "seeds")?;
            let seeds_arr = seeds_v
                .as_array()
                .ok_or_else(|| err(format!("seeds must be an array, got {}", shape(seeds_v))))?;
            if seeds_arr.is_empty() || seeds_arr.len() > 100_000 {
                return Err(err("seeds required (<= 100000)"));
            }
            let seeds: Vec<Mv> = seeds_arr
                .iter()
                .enumerate()
                .map(|(i, s)| point_at(s, &format!("seeds[{i}]")).map(point_mv))
                .collect::<Result<_, _>>()?;
            let distances: Vec<f64> = seeds.iter().map(|s| nz(mv_distance(&p, s))).collect();
            if distances.iter().any(|d| !d.is_finite()) {
                return Err(err("distance not finite"));
            }
            let nearest = distances
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.partial_cmp(b.1).unwrap().then(a.0.cmp(&b.0)))
                .unwrap()
                .0;
            Ok(serde_json::json!({"distances": distances, "nearest": nearest}))
        }
        "partition" => {
            // Borrowed shape/work caps before converting any point/seed.
            let points_v = field(input, "points")?;
            let points_arr = points_v
                .as_array()
                .ok_or_else(|| err(format!("points must be an array, got {}", shape(points_v))))?;
            let seeds_v = field(input, "seeds")?;
            let seeds_arr = seeds_v
                .as_array()
                .ok_or_else(|| err(format!("seeds must be an array, got {}", shape(seeds_v))))?;
            if seeds_arr.is_empty()
                || seeds_arr.len() > 100_000
                || points_arr.len() > 100_000
                || points_arr.len().saturating_mul(seeds_arr.len()) > 10_000_000
            {
                return Err(err("points/seeds exceed caps"));
            }
            let points: Vec<(f64, f64)> = points_arr
                .iter()
                .enumerate()
                .map(|(i, p)| point_at(p, &format!("points[{i}]")))
                .collect::<Result<_, _>>()?;
            let seeds: Vec<Mv> = seeds_arr
                .iter()
                .enumerate()
                .map(|(i, s)| point_at(s, &format!("seeds[{i}]")).map(point_mv))
                .collect::<Result<_, _>>()?;
            let mut regions: Vec<Vec<Value>> = vec![Vec::new(); seeds.len()];
            for p in &points {
                // Wave111: raw diffs overflowed to inf for both seeds and
                // tied to the first; half-differences preserve order.
                let idx = seeds
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let (sx, sy) = mv_point(s);
                        (i, (p.0 / 2.0 - sx / 2.0).hypot(p.1 / 2.0 - sy / 2.0))
                    })
                    .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap().then(a.0.cmp(&b.0)))
                    .unwrap()
                    .0;
                regions[idx].push(serde_json::json!([nz(p.0), nz(p.1)]));
            }
            Ok(serde_json::json!({"regions": regions}))
        }
        "rotate" => {
            let vp = point_at(field(input, "v")?, "v")?;
            let tp = point_at(field(input, "target")?, "target")?;
            let v = point_mv(vp);
            let angle = num(input, "angle")?;
            // Wave111: outer(v, target) overflowed at 1e200 scale
            // although the plane direction and rotated point are
            // finite; normalize direction vectors first.
            let vm = vp.0.abs().max(vp.1.abs());
            let tm = tp.0.abs().max(tp.1.abs());
            if vm == 0.0 || tm == 0.0 {
                let (x, y) = mv_point(&v);
                return Ok(serde_json::json!({"rotated": [x, y],
                    "mv": mv_json(&v, 2)}));
            }
            let plane = mv_grade(
                &mv_outer(
                    &point_mv((vp.0 / vm, vp.1 / vm)),
                    &point_mv((tp.0 / tm, tp.1 / tm)),
                ),
                2,
            );
            mv_finite(&plane, "plane")?;
            if plane.is_empty() {
                let (x, y) = mv_point(&v);
                return Ok(serde_json::json!({"rotated": [x, y],
                    "mv": mv_json(&v, 2)}));
            }
            // Grade-2 plane in Cl(n,0): inner(plane, plane) scalar is
            // -|plane|^2 (e12^2 = -1), so norm via reverse: |plane|^2.
            // Without this, norm_sq <= 0 always and rotate was identity.
            let norm_sq = mv_scalar(&mv_inner(&mv_reverse(&plane), &plane));
            if !norm_sq.is_finite() {
                return Err(err("plane norm not finite"));
            }
            if norm_sq <= 0.0 {
                let (x, y) = mv_point(&v);
                return Ok(serde_json::json!({"rotated": [x, y],
                    "mv": mv_json(&v, 2)}));
            }
            let plane_norm = mv_scale(&plane, 1.0 / norm_sq.sqrt());
            let rotor = mv_add(
                &[(Vec::new(), (angle / 2.0).cos())]
                    .into_iter()
                    .collect::<Mv>(),
                &mv_neg(&mv_scale(&plane_norm, (angle / 2.0).sin())),
            );
            let rotated = mv_mul(&mv_mul(&rotor, &v), &mv_reverse(&rotor));
            mv_finite(&rotated, "rotated")?;
            let (x, y) = mv_point(&rotated);
            Ok(serde_json::json!({"rotated": [nz(x), nz(y)], "mv": mv_json(&rotated, 2)}))
        }
        _ => unreachable!(),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "clifford-voronoi".to_string(), codon: "cl".to_string(),
        version: "1.0.0".to_string(), description: "Reference Clifford-algebra Voronoi organelle (ALGOS distilled/clifford_voronoi.py port)".to_string(),
        contracts: vec![
            Contract { op: "product".to_string(), description: "Geometric/inner/outer product + reverse/grade; grade default 1; integers within 2^53; 10000000 product work cap; blade indices strictly increasing in 1..=n; duplicate blade rejected; nonzero components retained".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"object","additionalProperties":false,"required":["n","components"],"properties":{"n":{"type":"integer","minimum":1,"maximum":1024},"components":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2}}}},"b":{"type":"object","additionalProperties":false,"required":["n","components"],"properties":{"n":{"type":"integer","minimum":1,"maximum":1024},"components":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2}}}},"grade":{"type":"integer","minimum":0,"maximum":1024,"default":1}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "distance".to_string(), description: "MV Euclidean distance + nearest seed; nearest tie first seed; integers within 2^53; nonzero components retained".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["point","seeds"],"properties":{"point":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"seeds":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "partition".to_string(), description: "Voronoi partition by MV distance; nearest tie first seed; integers within 2^53; 10000000 partition work cap".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points","seeds"],"properties":{"points":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}},"seeds":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "rotate".to_string(), description: "Rotor rotate point toward target; zero or parallel rotate unchanged; integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["v","target","angle"],"properties":{"v":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"target":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"angle":{"type":"number"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
        ],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
    }
}
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
