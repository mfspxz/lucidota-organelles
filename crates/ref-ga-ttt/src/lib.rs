//! ref-ga-ttt (codon `gr`) — exact port of
//! remote-migrations/diogenes/ALGOS/ga_ttt_rotor.py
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn exact_f64(v: &Value) -> Option<f64> {
    // Integer magnitude compared before conversion: beyond 2^53 as_f64 rounds.
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > (1u64 << 53) {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn nz(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| exact_f64(x).ok_or_else(|| err("finite numbers required")))
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact_f64(&input[key]).ok_or_else(|| err(format!("{key} required (finite number)")))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    matrix_capped(v, 512, 512, "W/x dimension exceeds 512")
}
fn matrix_capped(
    v: &Value,
    max_rows: usize,
    max_cols: usize,
    cap_msg: &str,
) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    // Borrowed shape caps before converting/cloning any element.
    if rows.len() > max_rows
        || rows
            .iter()
            .any(|r| r.as_array().is_some_and(|a| a.len() > max_cols))
    {
        return Err(err(cap_msg.to_string()));
    }
    rows.iter().map(f64_list).collect()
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
    // Scaled dot: products can overflow individually while the true
    // sum cancels to finite (1e308*2 + 1e308*(-2) = 0, not NaN).
    w.iter()
        .map(|row| {
            let direct: f64 = row.iter().zip(x).map(|(a, b)| a * b).sum();
            if direct.is_finite() {
                return direct;
            }
            let ma = row.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let mb = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            if ma == 0.0 || mb == 0.0 {
                return direct;
            }
            let scaled: f64 = row.iter().zip(x).map(|(a, b)| (a / ma) * (b / mb)).sum();
            if scaled == 0.0 {
                0.0
            } else {
                scaled * ma * mb
            }
        })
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
    let mut lst = indices.to_vec();
    let mut sign: i64 = 1;
    let mut n = lst.len();
    let mut i = 0usize;
    // ga_ttt_rotor _blade_sign restarts outer loop on cancellation.
    'outer: while i < n {
        let mut j = 0usize;
        while j + 1 < n.saturating_sub(i) {
            if lst[j] > lst[j + 1] {
                lst.swap(j, j + 1);
                sign *= -1;
            } else if lst[j] == lst[j + 1] {
                lst.drain(j..j + 2);
                n -= 2;
                i = 0;
                continue 'outer;
            }
            j += 1;
        }
        i += 1;
    }
    (lst, sign)
}
fn mv_clean(m: Mv) -> Mv {
    // Keep non-finite coefficients so finite checks reject them instead of
    // silently dropping NaN/inf terms (wave83 mutation M2 survived on this).
    m.into_iter()
        .filter(|(_, v)| !v.is_finite() || v.abs() > 1e-15)
        .collect()
}
fn mv_parse(v: &Value) -> Result<(Mv, i64), OrganelleError> {
    check_fields(v, &["n", "components"])?;
    let n = v["n"]
        .as_i64()
        .filter(|n| (0..=64).contains(n))
        .ok_or_else(|| err("mv.n must be an integer in [0, 64]"))?;
    let comps = v["components"]
        .as_array()
        .ok_or_else(|| err("mv.components required"))?;
    if comps.len() > 4096 {
        return Err(err("mv.components exceeds 4096"));
    }
    let mut m = Mv::new();
    let mut terms: BTreeMap<Vec<i64>, Vec<f64>> = BTreeMap::new();
    for pair in comps {
        let pair = pair
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or_else(|| err("component must be [blade, coef]"))?;
        let blade_arr = pair[0].as_array().ok_or_else(|| err("blade array"))?;
        if blade_arr.len() > 64 {
            return Err(err("blade exceeds 64 indices"));
        }
        let blade: Vec<i64> = blade_arr
            .iter()
            .map(|x| x.as_i64().ok_or_else(|| err("blade int")))
            .collect::<Result<_, _>>()?;
        // Canonical blades only: strictly increasing indices in [0, n).
        if blade.iter().any(|i| *i < 0 || *i >= n) || blade.windows(2).any(|w| w[0] >= w[1]) {
            return Err(err("blade indices must be strictly increasing in [0, n)"));
        }
        let coef = exact_f64(&pair[1]).ok_or_else(|| err("coef finite number"))?;
        // Sum duplicates before the clean threshold: many tiny coefs
        // can total above it (single tiny still dropped by mv_clean).
        terms.entry(blade).or_default().push(coef);
    }
    // Scaled duplicate sum: cancellation can keep the total finite even
    // when partial sums overflow.
    for (blade, cs) in terms {
        let scale = cs.iter().fold(0.0f64, |a, c| a.max(c.abs()));
        let total = if scale > 0.0 {
            cs.iter().map(|c| c / scale).sum::<f64>() * scale
        } else {
            0.0
        };
        m.insert(blade, total);
    }
    let m = mv_clean(m);
    mv_finite(&m)?;
    Ok((m, n))
}
fn mv_finite(m: &Mv) -> Result<(), OrganelleError> {
    if m.values().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(err("multivector result not finite"))
    }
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
fn mv_mul_raw(a: &Mv, b: &Mv) -> Mv {
    let mut r = Mv::new();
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
            *r.entry(blade).or_insert(0.0) += sign as f64 * ca * cb;
        }
    }
    r
}
fn mv_max_coef(a: &Mv) -> f64 {
    a.values().fold(0.0f64, |m, v| m.max(v.abs()))
}
fn mv_scaled(a: &Mv, s: f64) -> Mv {
    a.iter().map(|(k, v)| (k.clone(), v / s)).collect()
}
fn mv_mul(a: &Mv, b: &Mv) -> Mv {
    let direct = mv_mul_raw(a, b);
    if direct.values().all(|v| v.is_finite()) {
        return mv_clean(direct);
    }
    // Terms overflowed individually; cancellation may keep the true
    // product finite. Rescale inputs, recompute, rescale the result
    // (genuine overflow still lands non-finite and is rejected upstream).
    let (sa, sb) = (mv_max_coef(a), mv_max_coef(b));
    if sa == 0.0 || sb == 0.0 {
        return mv_clean(direct);
    }
    let scaled = mv_mul_raw(&mv_scaled(a, sa), &mv_scaled(b, sb));
    mv_clean(scaled.into_iter().map(|(k, v)| (k, v * sa * sb)).collect())
}
#[allow(dead_code)]
fn mv_inner(a: &Mv, b: &Mv) -> Mv {
    mv_scale(&mv_add(&mv_mul(a, b), &mv_mul(b, a)), 0.5)
}
fn mv_outer(a: &Mv, b: &Mv) -> Mv {
    let direct = mv_scale(&mv_add(&mv_mul(a, b), &mv_neg(&mv_mul(b, a))), 0.5);
    if direct.values().all(|v| v.is_finite()) {
        return direct;
    }
    let (sa, sb) = (mv_max_coef(a), mv_max_coef(b));
    if sa == 0.0 || sb == 0.0 {
        return direct;
    }
    let (as_, bs) = (mv_scaled(a, sa), mv_scaled(b, sb));
    let scaled = mv_scale(
        &mv_add(&mv_mul(&as_, &bs), &mv_neg(&mv_mul(&bs, &as_))),
        0.5,
    );
    mv_clean(scaled.into_iter().map(|(k, v)| (k, v * sa * sb)).collect())
}
fn rotor_nonzero(r: &Mv) -> bool {
    // Scaled norm: unscaled scalar can overflow to inf/NaN under cancellation.
    let s = mv_max_coef(r);
    if s == 0.0 {
        return false;
    }
    let rs = mv_scaled(r, s);
    mv_scalar(&mv_mul(&rs, &mv_reverse(&rs))) > 0.0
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
#[allow(dead_code)]
fn mv_grade(a: &Mv, k: usize) -> Mv {
    a.iter()
        .filter(|(b, _)| b.len() == k)
        .map(|(b, v)| (b.clone(), *v))
        .collect()
}
fn mv_scalar(a: &Mv) -> f64 {
    a.get(&Vec::new()).copied().unwrap_or(0.0)
}

fn vec_mv(v: &[f64], _n: i64) -> Mv {
    mv_clean(
        v.iter()
            .enumerate()
            .map(|(i, &x)| (vec![i as i64], x))
            .collect(),
    )
}
fn mv_vec(m: &Mv, n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n];
    for (blade, coef) in m {
        if blade.len() == 1 && blade[0] >= 0 && (blade[0] as usize) < n {
            out[blade[0] as usize] = *coef;
        }
    }
    out
}
fn apply_rotor(r: &Mv, x: &[f64]) -> Vec<f64> {
    let x_mv = vec_mv(x, x.len() as i64);
    mv_vec(&mv_mul(&mv_mul(r, &x_mv), &mv_reverse(r)), x.len())
}
fn forward(w: &[Vec<f64>], r: &Mv, x: &[f64], eta_w: f64, eta_r: f64) -> (Vec<Vec<f64>>, Mv) {
    let x_rot = apply_rotor(r, x);
    let pred = matvec(w, &x_rot);
    let residual: Vec<f64> = pred
        .iter()
        .enumerate()
        .map(|(i, p)| p - x_rot.get(i).copied().unwrap_or(0.0))
        .collect();
    let w_new: Vec<Vec<f64>> = w
        .iter()
        .enumerate()
        .map(|(i, row)| {
            row.iter()
                .enumerate()
                .map(|(j, wij)| wij - eta_w * 2.0 * residual[i] * x_rot[j])
                .collect()
        })
        .collect();
    let (d_out, d_in) = (w.len(), w.first().map_or(0, |r| r.len()));
    let (res_mv, x_mv) = if d_out != d_in {
        let dim = d_out.max(d_in);
        let mut pad_res = vec![0.0; dim];
        pad_res[..residual.len()].copy_from_slice(&residual);
        let mut pad_x = vec![0.0; dim];
        pad_x[..x_rot.len()].copy_from_slice(&x_rot);
        (vec_mv(&pad_res, dim as i64), vec_mv(&pad_x, dim as i64))
    } else {
        (
            vec_mv(&residual, d_out as i64),
            vec_mv(&x_rot, d_out as i64),
        )
    };
    // Project the bivector onto Cl(len(x)): residual components beyond
    // the rotor dimension otherwise emit blades with index >= n in an
    // n-dimensional rotor (its own parser rejects them).
    let biv: Mv = mv_outer(&x_mv, &res_mv)
        .into_iter()
        .filter(|(blade, _)| blade.iter().all(|i| (*i as usize) < x_rot.len()))
        .collect();
    let mut r_new = mv_add(r, &mv_neg(&mv_scale(&mv_mul(&biv, r), eta_r)));
    let norm_sq = mv_scalar(&mv_mul(&r_new, &mv_reverse(&r_new)));
    if norm_sq.is_finite() && norm_sq > 0.0 {
        r_new = mv_scale(&r_new, 1.0 / norm_sq.sqrt());
    } else if mv_max_coef(&r_new) > 0.0 && r_new.values().all(|v| v.is_finite()) {
        // Norm overflowed; normalize the scaled rotor instead of zeroing it.
        let s = mv_max_coef(&r_new);
        let rs = mv_scaled(&r_new, s);
        let ns = mv_scalar(&mv_mul(&rs, &mv_reverse(&rs)));
        if ns > 0.0 {
            r_new = mv_scale(&rs, 1.0 / ns.sqrt());
        }
    }
    (w_new, r_new)
}
fn residency(total_mb: i64) -> (&'static str, i64) {
    let budget = if total_mb != 0 {
        total_mb.min(4096)
    } else {
        4096
    };
    let resident = 1250 + 1200;
    (
        if resident <= budget { "allow" } else { "defer" },
        (budget - resident - 512).max(0),
    )
}

fn strict_bool(input: &Value, key: &str, default: bool) -> Result<bool, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| err(format!("{key} must be a boolean"))),
    }
}
fn gpu_total_mb(input: &Value) -> Result<i64, OrganelleError> {
    match input.get("gpu_total_mb") {
        None => Ok(4096),
        Some(v) => v
            .as_i64()
            .filter(|n| *n >= 0)
            .ok_or_else(|| err("gpu_total_mb must be an integer >= 0")),
    }
}
fn check_w_x(w: &[Vec<f64>], x: &[f64]) -> Result<(), OrganelleError> {
    if w.len() > 512 || x.len() > 512 {
        return Err(err("W/x dimension exceeds 512"));
    }
    if w.is_empty() || x.is_empty() {
        return Err(err("W and x must be non-empty"));
    }
    if w.iter().any(|row| row.len() != x.len()) {
        return Err(err("W rows must all have length len(x)"));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "product" => {
            check_fields(input, &["a", "b"])?;
            let (a, na) = mv_parse(&input["a"])?;
            let (b, nb) = mv_parse(&input["b"])?;
            if na != nb {
                return Err(err("multivector dimensions must match"));
            }
            let n = na;
            mv_finite(&mv_mul(&a, &b))?;
            mv_finite(&mv_outer(&a, &b))?;
            Ok(serde_json::json!({"geometric": mv_json(&mv_mul(&a, &b), n),
                "outer": mv_json(&mv_outer(&a, &b), n),
                "reverse_a": mv_json(&mv_reverse(&a), na),
                "scalar_a": nz(mv_scalar(&a))}))
        }
        "apply_rotor" => {
            check_fields(input, &["R", "x"])?;
            let (r, rn) = mv_parse(&input["R"])?;
            let x = f64_list(&input["x"])?;
            if x.is_empty() || x.len() as i64 != rn {
                return Err(err("x length must equal rotor dimension n >= 1"));
            }
            if !rotor_nonzero(&r) {
                return Err(err("rotor must be non-zero"));
            }
            let rotated = apply_rotor(&r, &x);
            if !rotated.iter().all(|v| v.is_finite()) {
                return Err(err("rotated result not finite"));
            }
            Ok(serde_json::json!({"rotated": rotated.iter().map(|v| nz(*v)).collect::<Vec<_>>()}))
        }
        "forward" => {
            check_fields(input, &["W", "R", "x", "eta_w", "eta_r"])?;
            // Optionals first: mistyped eta must not be masked by W/R/x.
            let eta_w = num_or(input, "eta_w", 0.01)?;
            let eta_r = num_or(input, "eta_r", 0.001)?;
            if eta_w < 0.0 || eta_r < 0.0 {
                return Err(err("eta_w/eta_r must be >= 0"));
            }
            let w = matrix(&input["W"])?;
            let (r, rn) = mv_parse(&input["R"])?;
            let x = f64_list(&input["x"])?;
            check_w_x(&w, &x)?;
            if rn != x.len() as i64 {
                return Err(err("rotor dimension must equal len(x)"));
            }
            if !rotor_nonzero(&r) {
                return Err(err("rotor must be non-zero"));
            }
            let (w_new, r_new) = forward(&w, &r, &x, eta_w, eta_r);
            if !w_new.iter().flatten().all(|v| v.is_finite()) {
                return Err(err("W_new not finite"));
            }
            mv_finite(&r_new)?;
            Ok(
                serde_json::json!({"W_new": w_new.iter().map(|row| row.iter().map(|v| nz(*v)).collect::<Vec<_>>()).collect::<Vec<_>>(), "R_new": mv_json(&r_new, rn)}),
            )
        }
        "hybrid" => {
            check_fields(
                input,
                &["x_seq", "W0", "R0", "eta_w", "eta_r", "gpu_total_mb"],
            )?;
            // Optionals first, then borrowed shape caps before conversion.
            let eta_w = num_or(input, "eta_w", 0.01)?;
            let eta_r = num_or(input, "eta_r", 0.001)?;
            if eta_w < 0.0 || eta_r < 0.0 {
                return Err(err("eta_w/eta_r must be >= 0"));
            }
            let total_mb = gpu_total_mb(input)?;
            let x_seq = matrix_capped(&input["x_seq"], 10_000, 512, "x_seq exceeds 10000 steps")?;
            let mut w = matrix(&input["W0"])?;
            let (mut r, rn) = mv_parse(&input["R0"])?;
            if !rotor_nonzero(&r) {
                return Err(err("rotor must be non-zero"));
            }
            let (decision, _) = residency(total_mb);
            let (ew, er) = if decision == "allow" {
                (eta_w, eta_r)
            } else {
                (eta_w * 0.5, eta_r * 0.5)
            };
            if x_seq.is_empty() {
                return Err(err("x_seq must be non-empty"));
            }
            let mut h = Vec::new();
            for x in &x_seq {
                check_w_x(&w, x)?;
                if rn != x.len() as i64 {
                    return Err(err("rotor dimension must equal len(x)"));
                }
                let (w2, r2) = forward(&w, &r, x, ew, er);
                if !w2.iter().flatten().all(|v| v.is_finite()) {
                    return Err(err("W not finite"));
                }
                mv_finite(&r2)?;
                w = w2;
                r = r2;
                h.push(matvec(&w, &apply_rotor(&r, x)));
            }
            if !h.iter().flatten().all(|v| v.is_finite()) {
                return Err(err("H not finite"));
            }
            Ok(
                serde_json::json!({"H": h.iter().map(|row| row.iter().map(|v| nz(*v)).collect::<Vec<_>>()).collect::<Vec<_>>(), "W_final": w.iter().map(|row| row.iter().map(|v| nz(*v)).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "R_final": mv_json(&r, rn), "decision": decision}),
            )
        }
        "residency" => {
            check_fields(input, &["gpu_total_mb", "include_gpu"])?;
            let include = strict_bool(input, "include_gpu", true)?;
            let supplied = gpu_total_mb(input)?;
            let total = if include { supplied } else { 4096 };
            let (decision, headroom) = residency(total);
            Ok(serde_json::json!({"decision": decision, "headroom": headroom}))
        }
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ga-ttt".to_string(),
        codon: "gr".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference GA-TTT rotor organelle (ALGOS ga_ttt_rotor.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "product".to_string(),
                description: "Geometric/outer product + reverse".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a", "b"],"properties":{"a":{"type":"object","additionalProperties":false,"required":["n","components"],"properties":{"n":{"type":"integer","minimum":0,"maximum":64},"components":{"type":"array","maxItems":4096}}},"b":{"type":"object","additionalProperties":false,"required":["n","components"],"properties":{"n":{"type":"integer","minimum":0,"maximum":64},"components":{"type":"array","maxItems":4096}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "apply_rotor".to_string(),
                description: "Rotor sandwich on vector".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["R", "x"],"properties":{"R":{"type":"object","additionalProperties":false,"required":["n","components"],"properties":{"n":{"type":"integer","minimum":0,"maximum":64},"components":{"type":"array","maxItems":4096}}},"x":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":64}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "forward".to_string(),
                description: "One hybrid TTT-GA step".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["W", "R", "x"],"properties":{"W":{"type":"array","maxItems":512},"R":{"type":"object"},"x":{"type":"array","maxItems":512},"eta_w":{"type":"number","minimum":0,"default":0.01},"eta_r":{"type":"number","minimum":0,"default":0.001}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "hybrid".to_string(),
                description: "Sequence hybrid with supplied W0/R0".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x_seq", "W0", "R0"],"properties":{"x_seq":{"type":"array","maxItems":10000},"W0":{"type":"array","maxItems":512},"R0":{"type":"object"},"eta_w":{"type":"number","minimum":0,"default":0.01},"eta_r":{"type":"number","minimum":0,"default":0.001},"gpu_total_mb":{"type":"integer","minimum":0,"default":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "residency".to_string(),
                description: "Dual-engine residency decision".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"gpu_total_mb":{"type":"integer","minimum":0,"default":4096},"include_gpu":{"type":"boolean","default":true}}}),
                mutation_class: None,
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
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
