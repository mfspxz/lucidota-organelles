//! ref-koopman (codon `ko`) — exact port of
//! remote-migrations/diogenes/ALGOS/koopman_operator.py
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
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    // Wave121: length cap before materializing (sibling hard-truth
    // caps at 100000); oversized x0/x was cloned whole first.
    let arr = v.as_array().ok_or_else(|| err("number array required"))?;
    if arr.len() > 100_000 {
        return Err(err("number array too long (max 100000)"));
    }
    arr.iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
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

type Cx = (f64, f64);
fn cx_add(a: Cx, b: Cx) -> Cx {
    (a.0 + b.0, a.1 + b.1)
}
fn cx_mul(a: Cx, b: Cx) -> Cx {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}
fn cx_conj(a: Cx) -> Cx {
    (a.0, -a.1)
}
fn cx_abs(a: Cx) -> f64 {
    (a.0 * a.0 + a.1 * a.1).sqrt()
}
// Symmetric Jacobi eigendecomposition: returns (eigenvalues, V columns).
fn jacobi_eig(a_in: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = a_in.len();
    let mut a = a_in.to_vec();
    let mut v: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    for _ in 0..200 {
        let mut off = 0.0;
        for i in 0..n {
            for j in i + 1..n {
                off += a[i][j] * a[i][j];
            }
        }
        if off.sqrt() < 1e-14 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = -0.5 * (2.0 * a[p][q]).atan2(a[p][p] - a[q][q]);
                // Use stable rotation via tau formulation equivalent angle:
                let (c, s) = (theta.cos(), theta.sin());
                for k in 0..n {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let (vkp, vkq) = (v[k][p], v[k][q]);
                    v[k][p] = c * vkp - s * vkq;
                    v[k][q] = s * vkp + c * vkq;
                }
            }
        }
    }
    ((0..n).map(|i| a[i][i]).collect(), v)
}
// Complex QR iteration with Wilkinson shift for eigenvalues+vectors of
// small dense real matrix. Returns (eigenvalues, W columns as rows-major
// matrix W[row][col]).
fn cx_eig(a_in: &[Vec<f64>]) -> (Vec<Cx>, Vec<Vec<Cx>>) {
    let n = a_in.len();
    if n == 1 {
        return (vec![(a_in[0][0], 0.0)], vec![vec![(1.0, 0.0)]]);
    }
    let mut a: Vec<Vec<Cx>> = a_in
        .iter()
        .map(|r| r.iter().map(|&x| (x, 0.0)).collect())
        .collect();
    let mut vecs: Vec<Vec<Cx>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| if i == j { (1.0, 0.0) } else { (0.0, 0.0) })
                .collect()
        })
        .collect();
    let mut active = n;
    let mut iter = 0;
    while active > 1 && iter < 5000 {
        iter += 1;
        // deflate tiny subdiagonals
        for i in 1..active {
            if cx_abs(a[i][i - 1]) < 1e-13 * (cx_abs(a[i - 1][i - 1]) + cx_abs(a[i][i]) + 1e-300) {
                a[i][i - 1] = (0.0, 0.0);
            }
        }
        if cx_abs(a[active - 1][active - 2]) == 0.0 {
            active -= 1;
            continue;
        }
        // shift: eigenvalue of trailing 2x2 closer to a[active-1][active-1]
        let (p, q, r, s) = (
            a[active - 2][active - 2],
            a[active - 2][active - 1],
            a[active - 1][active - 2],
            a[active - 1][active - 1],
        );
        let tr = cx_add(p, s);
        let det = cx_add(cx_mul(p, s), (-cx_mul(q, r).0, -cx_mul(q, r).1));
        let disc = cx_add(cx_mul(tr, tr), (-4.0 * det.0, -4.0 * det.1));
        let sq = {
            let m = cx_abs(disc).sqrt();
            let ang = 0.5 * disc.1.atan2(disc.0);
            (m * ang.cos(), m * ang.sin())
        };
        let e1 = ((tr.0 + sq.0) / 2.0, (tr.1 + sq.1) / 2.0);
        let e2 = ((tr.0 - sq.0) / 2.0, (tr.1 - sq.1) / 2.0);
        let shift = if cx_abs(cx_add(e1, (-s.0, -s.1))) < cx_abs(cx_add(e2, (-s.0, -s.1))) {
            e1
        } else {
            e2
        };
        // QR of (A_active - shift I) via Householder, apply RQ + shift.
        let m = active;
        let mut b: Vec<Vec<Cx>> = (0..m)
            .map(|i| {
                (0..m)
                    .map(|j| {
                        let mut v = a[i][j];
                        if i == j {
                            v = cx_add(v, (-shift.0, -shift.1));
                        }
                        v
                    })
                    .collect()
            })
            .collect();
        let mut qmat: Vec<Vec<Cx>> = (0..m)
            .map(|i| {
                (0..m)
                    .map(|j| if i == j { (1.0, 0.0) } else { (0.0, 0.0) })
                    .collect()
            })
            .collect();
        for k in 0..m - 1 {
            let mut norm = 0.0;
            for i in k..m {
                norm += cx_abs(b[i][k]).powi(2);
            }
            norm = norm.sqrt();
            if norm < 1e-300 {
                continue;
            }
            let alpha = b[k][k];
            let phase = if cx_abs(alpha) > 0.0 {
                (alpha.0 / cx_abs(alpha), alpha.1 / cx_abs(alpha))
            } else {
                (1.0, 0.0)
            };
            let mut u: Vec<Cx> = (k..m).map(|i| b[i][k]).collect();
            u[0] = cx_add(u[0], cx_mul(phase, (norm, 0.0)));
            let unorm = u.iter().map(|x| cx_abs(*x).powi(2)).sum::<f64>().sqrt();
            if unorm < 1e-300 {
                continue;
            }
            for x in u.iter_mut() {
                *x = (x.0 / unorm, x.1 / unorm);
            }
            // b = (I - 2 u u^H) b ; qmat = qmat (I - 2 u u^H)
            for j in k..m {
                let mut d: Cx = (0.0, 0.0);
                for (idx, i) in (k..m).enumerate() {
                    d = cx_add(d, cx_mul(cx_conj(u[idx]), b[i][j]));
                }
                for (idx, i) in (k..m).enumerate() {
                    let sub = cx_mul((2.0, 0.0), cx_mul(u[idx], d));
                    b[i][j] = cx_add(b[i][j], (-sub.0, -sub.1));
                }
            }
            for i in 0..m {
                let mut d: Cx = (0.0, 0.0);
                for (idx, j) in (k..m).enumerate() {
                    d = cx_add(d, cx_mul(qmat[i][j], u[idx]));
                }
                for (idx, j) in (k..m).enumerate() {
                    let sub = cx_mul((2.0, 0.0), cx_mul(d, cx_conj(u[idx])));
                    qmat[i][j] = cx_add(qmat[i][j], (-sub.0, -sub.1));
                }
            }
        }
        // a_active = R Q + shift I ; vecs_active *= Q
        let mut newa = vec![vec![(0.0, 0.0); m]; m];
        for i in 0..m {
            for j in 0..m {
                let mut acc: Cx = (0.0, 0.0);
                for k in 0..m {
                    acc = cx_add(acc, cx_mul(b[i][k], qmat[k][j]));
                }
                if i == j {
                    acc = cx_add(acc, shift);
                }
                newa[i][j] = acc;
            }
        }
        for i in 0..m {
            for j in 0..m {
                a[i][j] = newa[i][j];
            }
        }
        let mut newv = vecs.clone();
        for i in 0..n {
            for j in 0..m {
                let mut acc: Cx = (0.0, 0.0);
                for k in 0..m {
                    acc = cx_add(acc, cx_mul(vecs[i][k], qmat[k][j]));
                }
                newv[i][j] = acc;
            }
        }
        vecs = newv;
    }
    let eigenvalues: Vec<Cx> = (0..n).map(|i| a[i][i]).collect();
    // Eigenvectors of original via inverse-free back-substitution is
    // ill-posed for defective cases; instead solve (A - lam I) w = 0 by
    // Gaussian elimination with partial pivoting per eigenvalue.
    let mut w_cols: Vec<Vec<Cx>> = Vec::new();
    for &lam in &eigenvalues {
        let mut mtx: Vec<Vec<Cx>> = (0..n)
            .map(|i| {
                (0..n)
                    .map(|j| {
                        let mut v = (a_in[i][j], 0.0);
                        if i == j {
                            v = cx_add(v, (-lam.0, -lam.1));
                        }
                        v
                    })
                    .collect()
            })
            .collect();
        let mut piv_col: Vec<Option<usize>> = vec![None; n];
        let mut row = 0usize;
        for col in 0..n {
            if row >= n {
                break;
            }
            let mut best = row;
            let mut best_abs = cx_abs(mtx[row][col]);
            for i in row + 1..n {
                if cx_abs(mtx[i][col]) > best_abs {
                    best_abs = cx_abs(mtx[i][col]);
                    best = i;
                }
            }
            if best_abs < 1e-12 {
                continue;
            }
            mtx.swap(row, best);
            piv_col[col] = Some(row);
            let piv = mtx[row][col];
            let inv = (piv.0 / cx_abs(piv).powi(2), -piv.1 / cx_abs(piv).powi(2));
            for j in col..n {
                mtx[row][j] = cx_mul(mtx[row][j], inv);
            }
            for i in 0..n {
                if i != row && cx_abs(mtx[i][col]) > 0.0 {
                    let f = mtx[i][col];
                    for j in col..n {
                        let sub = cx_mul(f, mtx[row][j]);
                        mtx[i][j] = cx_add(mtx[i][j], (-sub.0, -sub.1));
                    }
                }
            }
            row += 1;
        }
        let free: Vec<usize> = (0..n).filter(|c| piv_col[*c].is_none()).collect();
        let mut w = vec![(0.0, 0.0); n];
        if let Some(&f) = free.first() {
            w[f] = (1.0, 0.0);
            for col in 0..n {
                if let Some(r) = piv_col[col] {
                    w[col] = (-mtx[r][f].0, -mtx[r][f].1);
                }
            }
        } else {
            w[n - 1] = (1.0, 0.0);
        }
        let norm = w.iter().map(|x| cx_abs(*x).powi(2)).sum::<f64>().sqrt();
        if norm > 0.0 {
            for x in w.iter_mut() {
                *x = (x.0 / norm, x.1 / norm);
            }
        }
        w_cols.push(w);
    }
    let w_mat: Vec<Vec<Cx>> = (0..n)
        .map(|i| (0..n).map(|j| w_cols[j][i]).collect())
        .collect();
    (eigenvalues, w_mat)
}
fn cx_mat_json(m: &[Vec<Cx>]) -> Value {
    serde_json::json!(m
        .iter()
        .map(|r| r
            .iter()
            .map(|c| serde_json::json!([c.0, c.1]))
            .collect::<Vec<_>>())
        .collect::<Vec<_>>())
}
fn dmd(
    x: &[Vec<f64>],
    xp: &[Vec<f64>],
    rank: usize,
) -> Result<(Vec<Cx>, Vec<Vec<Cx>>, Vec<Vec<Cx>>, usize), OrganelleError> {
    let d = x.len();
    let t = x.first().map_or(0, |r| r.len());
    if d == 0 || t == 0 || xp.len() != d {
        return Err(err("X/X_prime shape mismatch"));
    }
    let r = rank.min(d).min(t);
    if r == 0 {
        return Err(err("rank must be positive"));
    }
    // Wave88: rescale jointly by max magnitude. Eigenvalues and K are
    // scale-invariant; the Gram matrix neither overflows at 1e200 nor
    // underflows past the absolute singular floor at 1e-16. Modes
    // (phi) are scaled back below, preserving output semantics.
    let scale = x
        .iter()
        .chain(xp.iter())
        .flat_map(|row| row.iter())
        .fold(0.0f64, |a, v| a.max(v.abs()));
    let x_owned: Vec<Vec<f64>>;
    let xp_owned: Vec<Vec<f64>>;
    let (x, xp) = if scale > 0.0 && scale != 1.0 {
        x_owned = x
            .iter()
            .map(|row| row.iter().map(|v| v / scale).collect())
            .collect();
        xp_owned = xp
            .iter()
            .map(|row| row.iter().map(|v| v / scale).collect())
            .collect();
        (&x_owned[..], &xp_owned[..])
    } else {
        (x, xp)
    };
    // SVD of X via Gram eigendecomposition X X^T = U S^2 U^T.
    let gram = matmul(x, &transpose(x));
    let (evals, u_full) = jacobi_eig(&gram);
    let mut order: Vec<usize> = (0..d).collect();
    order.sort_by(|&a, &b| evals[b].partial_cmp(&evals[a]).unwrap());
    let mut u = vec![vec![0.0; r]; d];
    let mut s = vec![0.0; r];
    for (j, &oi) in order.iter().take(r).enumerate() {
        s[j] = evals[oi].max(0.0).sqrt();
        for i in 0..d {
            u[i][j] = u_full[i][oi];
        }
    }
    if s.iter().any(|&v| v < 1e-14) {
        return Err(err(
            "rank-deficient X: singular value ~0 (numpy pinv path not ported)",
        ));
    }
    // Vt = S^-1 U^T X  (r x T); K_tilde = U^T X' V S^-1
    let utx = matmul(&transpose(&u), x);
    let vt: Vec<Vec<f64>> = utx
        .iter()
        .enumerate()
        .map(|(i, row)| row.iter().map(|v| v / s[i]).collect())
        .collect();
    let v = transpose(&vt);
    let mut k_tilde = matmul(&matmul(&transpose(&u), xp), &v);
    for row in k_tilde.iter_mut() {
        for j in 0..r {
            row[j] /= s[j];
        }
    }
    let (eigenvalues, w) = cx_eig(&k_tilde);
    // Phi = X' V S^-1 W
    let mut xpv = matmul(xp, &v);
    for row in xpv.iter_mut() {
        for j in 0..r {
            row[j] /= s[j];
        }
    }
    let phi: Vec<Vec<Cx>> = (0..d)
        .map(|i| {
            (0..r)
                .map(|j| {
                    let mut acc: Cx = (0.0, 0.0);
                    for k in 0..r {
                        acc = cx_add(acc, cx_mul((xpv[i][k], 0.0), w[k][j]));
                    }
                    acc
                })
                .collect()
        })
        .collect();
    // K = Phi diag(lam) pinv(Phi); pinv via normal equations.
    let pinv: Vec<Vec<Cx>> = if r <= d {
        // (Phi^H Phi)^-1 Phi^H
        let mut g = vec![vec![(0.0, 0.0); r]; r];
        for i in 0..r {
            for j in 0..r {
                let mut acc: Cx = (0.0, 0.0);
                for k in 0..d {
                    acc = cx_add(acc, cx_mul(cx_conj(phi[k][i]), phi[k][j]));
                }
                g[i][j] = acc;
            }
        }
        let ginv = cx_inverse(&g)?;
        (0..r)
            .map(|i| {
                (0..d)
                    .map(|j| {
                        let mut acc: Cx = (0.0, 0.0);
                        for k in 0..r {
                            acc = cx_add(acc, cx_mul(ginv[i][k], cx_conj(phi[j][k])));
                        }
                        acc
                    })
                    .collect()
            })
            .collect()
    } else {
        let mut g = vec![vec![(0.0, 0.0); d]; d];
        for i in 0..d {
            for j in 0..d {
                let mut acc: Cx = (0.0, 0.0);
                for k in 0..r {
                    acc = cx_add(acc, cx_mul(phi[i][k], cx_conj(phi[j][k])));
                }
                g[i][j] = acc;
            }
        }
        let ginv = cx_inverse(&g)?;
        (0..r)
            .map(|i| {
                (0..d)
                    .map(|j| {
                        let mut acc: Cx = (0.0, 0.0);
                        for k in 0..d {
                            acc = cx_add(acc, cx_mul(cx_conj(phi[k][i]), ginv[k][j]));
                        }
                        acc
                    })
                    .collect()
            })
            .collect()
    };
    let k_approx: Vec<Vec<Cx>> = (0..d)
        .map(|i| {
            (0..d)
                .map(|j| {
                    let mut acc: Cx = (0.0, 0.0);
                    for k in 0..r {
                        acc = cx_add(acc, cx_mul(cx_mul(phi[i][k], eigenvalues[k]), pinv[k][j]));
                    }
                    acc
                })
                .collect()
        })
        .collect();
    // Modes scale with the data; K above was computed from the
    // scaled modes (invariant, and its Gram cannot overflow).
    let phi: Vec<Vec<Cx>> = phi
        .iter()
        .map(|row| row.iter().map(|c| (c.0 * scale, c.1 * scale)).collect())
        .collect();
    Ok((eigenvalues, phi, k_approx, r))
}
fn cx_inverse(a: &[Vec<Cx>]) -> Result<Vec<Vec<Cx>>, OrganelleError> {
    let n = a.len();
    let mut m: Vec<Vec<Cx>> = (0..n)
        .map(|i| {
            let mut row = a[i].to_vec();
            row.extend((0..n).map(|j| if i == j { (1.0, 0.0) } else { (0.0, 0.0) }));
            row
        })
        .collect();
    for col in 0..n {
        let mut best = col;
        let mut best_abs = cx_abs(m[col][col]);
        for i in col + 1..n {
            if cx_abs(m[i][col]) > best_abs {
                best_abs = cx_abs(m[i][col]);
                best = i;
            }
        }
        if best_abs < 1e-300 {
            return Err(err("singular matrix in pinv"));
        }
        m.swap(col, best);
        let piv = m[col][col];
        let inv = (piv.0 / cx_abs(piv).powi(2), -piv.1 / cx_abs(piv).powi(2));
        for j in 0..2 * n {
            m[col][j] = cx_mul(m[col][j], inv);
        }
        for i in 0..n {
            if i != col && cx_abs(m[i][col]) > 0.0 {
                let f = m[i][col];
                for j in 0..2 * n {
                    let sub = cx_mul(f, m[col][j]);
                    m[i][j] = cx_add(m[i][j], (-sub.0, -sub.1));
                }
            }
        }
    }
    Ok(m.iter().map(|r| r[n..].to_vec()).collect())
}
// Wave56 caps: quadratic lift, cubic DMD and forecast work were
// unbounded; ragged matrices panicked in transpose/matmul indexing;
// shape mismatches silently zip-truncated; mistyped degree/rank/steps
// silently defaulted; overflow serialized as JSON null.
const MAX_LIFT_DIM: usize = 512;
const MAX_DIM: usize = 64;
const MAX_ROWS: usize = 10_000;
const MAX_ELEMENTS: usize = 100_000;
const MAX_STEPS: usize = 10_000;
const MAX_FORECAST_CELLS: usize = 200_000;

/// Wave157: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave157: name the actual JSON shape; missing vs null vs mistyped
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
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
fn num_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if arr.len() > 100_000 {
        return Err(err(format!("{name} too long (max 100000)")));
    }
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}] must be a finite number element, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
fn check_fields(input: &Value, op: &str, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field \"{}\" for op {op}", echo(k))));
        }
    }
    Ok(())
}

fn checked_matrix(v: &Value, name: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    // Wave157: caps are decided from the declared shape before any
    // row is materialized (an oversized matrix was cloned whole
    // first, and rows*width could overflow), and mistyped elements
    // name their index and actual shape.
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if rows.is_empty() {
        return Err(err(format!("{name} must be a non-empty matrix")));
    }
    if rows.len() > MAX_ROWS {
        return Err(err(format!("{name} exceeds size caps")));
    }
    let mut width: Option<usize> = None;
    for (i, row) in rows.iter().enumerate() {
        let r = row
            .as_array()
            .ok_or_else(|| err(format!("{name}[{i}] must be an array, got {}", shape(row))))?;
        if r.is_empty() {
            return Err(err(format!("{name} must be a non-empty matrix")));
        }
        match width {
            None => width = Some(r.len()),
            Some(w) if w != r.len() => {
                return Err(err(format!("{name} rows must all have the same length")))
            }
            _ => {}
        }
    }
    let width = width.unwrap_or(0);
    if rows
        .len()
        .checked_mul(width)
        .is_none_or(|n| n > MAX_ELEMENTS)
    {
        return Err(err(format!("{name} exceeds size caps")));
    }
    rows.iter()
        .enumerate()
        .map(|(i, row)| num_list(row, &format!("{name}[{i}]")))
        .collect()
}

fn opt_usize(input: &Value, key: &str, default: Option<usize>) -> Result<usize, OrganelleError> {
    match input.get(key) {
        None => default.ok_or_else(|| {
            err(format!(
                "{key}: missing required field (non-negative integer)"
            ))
        }),
        // Wave121: bound in u64 before casting (32-bit truncation).
        // Wave157: missing vs null vs mistyped named distinctly.
        Some(v) => v
            .as_u64()
            .filter(|n| *n <= 1_000_000)
            .map(|n| n as usize)
            .ok_or_else(|| {
                err(format!(
                    "{key} must be an integer in 0..=1000000, got {}",
                    shape(v)
                ))
            }),
    }
}

fn finite_vec(v: &[f64], what: &str) -> Result<(), OrganelleError> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(err(format!("{what} overflowed to a non-finite value")));
    }
    Ok(())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "lift" => {
            check_fields(input, op, &["x", "degree"])?;
            // Wave88: scalar config validated before the array so a
            // malformed x cannot mask a mistyped degree.
            let degree = match input.get("degree") {
                None => 2,
                Some(v) => v
                    .as_i64()
                    .filter(|d| (1..=1_000_000).contains(d))
                    .ok_or_else(|| {
                        err(format!(
                            "degree must be an integer in 1..=1000000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let x = num_list(field(input, "x")?, "x")?;
            if x.is_empty() || x.len() > MAX_LIFT_DIM {
                return Err(err("x must have 1..=512 entries"));
            }
            if degree == 1 {
                return Ok(serde_json::json!({"lifted": x}));
            }
            let mut out = x.clone();
            out.extend(x.iter().map(|v| v * v));
            for i in 0..x.len() {
                for j in i + 1..x.len() {
                    out.push(x[i] * x[j]);
                }
            }
            finite_vec(&out, "lifted")?;
            Ok(serde_json::json!({"lifted": out,
                "warning": if degree > 2 {
                    Value::String(format!(
                        "observable_lift: degree {degree} not implemented; using degree=2."))
                } else { Value::Null }}))
        }
        "dmd" | "fit" => {
            // Wave88: rank scalar first (see lift).
            let rank = opt_usize(input, "rank", Some(10))?;
            if rank == 0 {
                return Err(err("rank must be positive"));
            }
            let (x, xp, rank) = if op == "dmd" {
                check_fields(input, op, &["X", "X_prime", "rank"])?;
                let x = checked_matrix(field(input, "X")?, "X")?;
                let xp = checked_matrix(field(input, "X_prime")?, "X_prime")?;
                if x.len() != xp.len() || x[0].len() != xp[0].len() {
                    return Err(err("X/X_prime shape mismatch"));
                }
                if x.len() > MAX_DIM {
                    return Err(err("X dimension exceeds 64"));
                }
                (x, xp, rank)
            } else {
                check_fields(input, op, &["trajectory", "rank"])?;
                let traj = checked_matrix(field(input, "trajectory")?, "trajectory")?;
                if traj.len() < 2 {
                    return Err(err("trajectory must have at least 2 time steps"));
                }
                if traj[0].len() > MAX_DIM {
                    return Err(err("trajectory dimension exceeds 64"));
                }
                (
                    transpose(&traj[..traj.len() - 1]),
                    transpose(&traj[1..]),
                    rank,
                )
            };
            let (evals, phi, k, r) = dmd(&x, &xp, rank)?;
            let out = serde_json::json!({
                "eigenvalues": evals.iter()
                    .map(|c| serde_json::json!([c.0, c.1])).collect::<Vec<_>>(),
                "eigenvectors": cx_mat_json(&phi),
                "K": cx_mat_json(&k), "rank": r});
            // Non-finite results would serialize as JSON null entries.
            fn any_null_number(v: &Value) -> bool {
                match v {
                    Value::Null => true,
                    Value::Array(a) => a.iter().any(any_null_number),
                    Value::Object(m) => m.values().any(any_null_number),
                    _ => false,
                }
            }
            if any_null_number(&out) {
                return Err(err("dmd result overflowed to a non-finite value"));
            }
            Ok(out)
        }
        "forecast" | "reconstruction" => {
            if op == "forecast" {
                check_fields(input, op, &["K", "x0", "steps"])?;
            } else {
                check_fields(input, op, &["K", "trajectory"])?;
            }
            // Wave88: steps scalar before K matrix (forecast only).
            let steps_opt = if op == "forecast" {
                let s = opt_usize(input, "steps", None)?;
                if s > MAX_STEPS {
                    return Err(err("steps exceeds forecast work caps"));
                }
                Some(s)
            } else {
                None
            };
            let k = checked_matrix(field(input, "K")?, "K")?;
            let dim = k.len();
            if dim > MAX_DIM || k.iter().any(|r| r.len() != dim) {
                return Err(err("K must be a square matrix of dimension 1..=64"));
            }
            let forecast = |x0: &[f64], steps: usize| -> Result<Vec<Vec<f64>>, OrganelleError> {
                let mut x = x0.to_vec();
                let mut out = Vec::new();
                for _ in 0..steps {
                    x = matvec(&k, &x);
                    finite_vec(&x, "forecast")?;
                    out.push(x.clone());
                }
                Ok(out)
            };
            if op == "forecast" {
                let steps = steps_opt.unwrap();
                if steps * dim > MAX_FORECAST_CELLS {
                    return Err(err("steps exceeds forecast work caps"));
                }
                let x0 = num_list(field(input, "x0")?, "x0")?;
                if x0.len() != dim {
                    return Err(err("x0 length must match K dimension"));
                }
                Ok(serde_json::json!({"forecast": forecast(&x0, steps)?}))
            } else {
                let traj = checked_matrix(field(input, "trajectory")?, "trajectory")?;
                if traj.len() < 2 {
                    return Err(err("trajectory too short"));
                }
                if traj[0].len() != dim {
                    return Err(err("trajectory width must match K dimension"));
                }
                if (traj.len() - 1) * dim > MAX_FORECAST_CELLS {
                    return Err(err("trajectory exceeds reconstruction work caps"));
                }
                let pred = forecast(&traj[0], traj.len() - 1)?;
                // Wave88: scale by max |diff| so squared terms neither
                // overflow the accumulator nor lose a finite mean.
                let mut max_diff = 0.0f64;
                let mut count = 0usize;
                for (p, a) in pred.iter().zip(&traj[1..]) {
                    for (pv, av) in p.iter().zip(a) {
                        max_diff = max_diff.max((pv - av).abs());
                        count += 1;
                    }
                }
                let mse = if max_diff == 0.0 {
                    0.0
                } else {
                    let mut acc = 0.0;
                    for (p, a) in pred.iter().zip(&traj[1..]) {
                        for (pv, av) in p.iter().zip(a) {
                            let d = (pv - av) / max_diff;
                            acc += d * d;
                        }
                    }
                    let root = max_diff * (acc / count as f64).sqrt();
                    root * root
                };
                if !mse.is_finite() {
                    return Err(err("mse overflowed to a non-finite value"));
                }
                Ok(serde_json::json!({"mse": mse}))
            }
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "koopman".to_string(),
        codon: "ko".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Koopman/DMD organelle (ALGOS koopman_operator.py port); strict input: missing/null/mistyped fields and mistyped elements named by shape, extended invisible characters masked in error echoes".to_string(),
        contracts: vec![
            Contract {
                op: "lift".to_string(),
                description: "Polynomial observable lift degree 1/2".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x"],"additionalProperties":false,"properties":{"x":{"type":"array","minItems":1,"maxItems":512,"items":{"type":"number"}},"degree":{"type":"integer","minimum":1,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "dmd".to_string(),
                description: "DMD eigenvalues/modes/K approx (complex as [re,im])".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["X","X_prime"],"additionalProperties":false,"properties":{"X":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"X_prime":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"rank":{"type":"integer","minimum":1,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "fit".to_string(),
                description: "Fit Koopman from trajectory".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["trajectory"],"additionalProperties":false,"properties":{"trajectory":{"type":"array","minItems":2,"maxItems":10000,"items":{"type":"array","maxItems":64,"items":{"type":"number"}}},"rank":{"type":"integer","minimum":1,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "forecast".to_string(),
                description: "Forecast with supplied real K".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x0","K","steps"],"additionalProperties":false,"properties":{"K":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"array","maxItems":64,"items":{"type":"number"}}},"x0":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"number"}},"steps":{"type":"integer","minimum":0,"maximum":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "reconstruction".to_string(),
                description: "Reconstruction MSE with supplied real K".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["trajectory","K"],"additionalProperties":false,"properties":{"K":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"array","maxItems":64,"items":{"type":"number"}}},"trajectory":{"type":"array","minItems":2,"maxItems":10000,"items":{"type":"array","maxItems":64,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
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
