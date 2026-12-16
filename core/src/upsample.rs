//! RGB to a smooth reflectance spectrum (4.1), after Jakob and Hanika 2019. Own solver, no film data involved.

use crate::spectra::*;
use rayon::prelude::*;
use std::sync::OnceLock;

/// Table size per axis.
pub const G: usize = 64;

/// Reflectances for colours whose largest channel is 0.5. Index: [largest][next channel][channel after], each 0..1 of the largest.
/// Brightness is factored out, so exposure stays exactly proportional to light.
pub fn table() -> &'static Vec<[f32; N]> {
    static T: OnceLock<Vec<[f32; N]>> = OnceLock::new();
    T.get_or_init(|| {
        (0..3 * G * G)
            .into_par_iter()
            .map(|i| {
                let (m, a, b) = (i / (G * G), i / G % G, i % G);
                let mut rgb = [0.5; 3];
                rgb[(m + 1) % 3] = 0.5 * a as f64 / (G - 1) as f64;
                rgb[(m + 2) % 3] = 0.5 * b as f64 / (G - 1) as f64;
                reflectance(apply(scene_to_xyz55(), rgb)).map(|v| v as f32)
            })
            .collect()
    })
}

/// Bilinear lookup in a table laid out like `table()`, scaled back to the colour's brightness.
#[inline]
pub fn lookup(t: &[[f32; 3]], rgb: [f32; 3]) -> [f32; 3] {
    let k = if rgb[0] >= rgb[1] && rgb[0] >= rgb[2] { 0 } else if rgb[1] >= rgb[2] { 1 } else { 2 };
    let m = rgb[k];
    if !(m > 1e-9) {
        return [0.0; 3];
    }
    let s = (G - 1) as f32 / m;
    let (u, v) = (rgb[(k + 1) % 3] * s, rgb[(k + 2) % 3] * s);
    let (i, j) = ((u as usize).min(G - 2), (v as usize).min(G - 2));
    let (fu, fv) = (u - i as f32, v - j as f32);
    let p = k * G * G + i * G + j;
    let (a, b, c, d) = (&t[p], &t[p + 1], &t[p + G], &t[p + G + 1]);
    std::array::from_fn(|n| m * ((a[n] * (1.0 - fv) + b[n] * fv) * (1.0 - fu) + (c[n] * (1.0 - fv) + d[n] * fv) * fu))
}

/// Spectrum 0.5 + 0.5 x / sqrt(1 + x^2) with x a quadratic in wavelength, solved so it has the given XYZ under D55.
pub fn reflectance(target: V3) -> Spec {
    let c = cie();
    let w = white(&c.d55);
    let yn: f64 = (0..N).map(|i| c.cmf[i][1] * c.d55[i]).sum();
    let goal = lab(target, w);
    let basis = |i: usize| {
        let t = (nm(i) - 380.0) / 400.0;
        [t * t, t, 1.0]
    };
    let spectrum = |q: V3| -> ([f64; N], Spec) {
        let x: [f64; N] = std::array::from_fn(|i| {
            let b = basis(i);
            q[0] * b[0] + q[1] * b[1] + q[2] * b[2]
        });
        (x, x.map(|x| 0.5 + 0.5 * x / (1.0 + x * x).sqrt()))
    };
    let xyz = |s: &Spec| -> V3 {
        let mut o = [0.0; 3];
        for i in 0..N {
            for k in 0..3 {
                o[k] += s[i] * c.cmf[i][k] * c.d55[i] / yn;
            }
        }
        o
    };
    let diff = |l: V3| [l[0] - goal[0], l[1] - goal[1], l[2] - goal[2]];
    let sq = |r: V3| r[0] * r[0] + r[1] * r[1] + r[2] * r[2];

    let y = target[1].clamp(0.01, 0.99) - 0.5;
    let mut q = [0.0, 0.0, y / (0.25 - y * y).sqrt()];
    let mut mu = 1e-2;
    let (mut x, mut s) = spectrum(q);
    let mut r = diff(lab(xyz(&s), w));
    for _ in 0..60 {
        if sq(r) < 1e-12 {
            break;
        }
        // Damped Gauss-Newton on the Lab difference.
        let p = xyz(&s);
        let df: V3 = std::array::from_fn(|k| {
            let t = p[k] / w[k];
            (if t > LAB_E { t.cbrt().powi(-2) / 3.0 } else { LAB_K / 116.0 }) / w[k]
        });
        let mut dx = [[0.0; 3]; 3];
        for i in 0..N {
            let ds = 0.5 * (1.0 + x[i] * x[i]).powf(-1.5) * c.d55[i] / yn;
            let b = basis(i);
            for k in 0..3 {
                for j in 0..3 {
                    dx[k][j] += ds * b[j] * c.cmf[i][k] * df[k];
                }
            }
        }
        let jac: M3 = [
            std::array::from_fn(|j| 116.0 * dx[1][j]),
            std::array::from_fn(|j| 500.0 * (dx[0][j] - dx[1][j])),
            std::array::from_fn(|j| 200.0 * (dx[1][j] - dx[2][j])),
        ];
        let mut h: M3 = std::array::from_fn(|a| std::array::from_fn(|b| (0..3).map(|k| jac[k][a] * jac[k][b]).sum()));
        let g: V3 = std::array::from_fn(|a| (0..3).map(|k| jac[k][a] * r[k]).sum());
        for k in 0..3 {
            h[k][k] += mu * (h[k][k] + 1e-6);
        }
        let d = solve(&h, g);
        let q2: V3 = std::array::from_fn(|k| (q[k] - d[k]).clamp(-2000.0, 2000.0));
        let (x2, s2) = spectrum(q2);
        let r2 = diff(lab(xyz(&s2), w));
        if sq(r2) < sq(r) {
            (q, x, s, r) = (q2, x2, s2, r2);
            mu = (mu / 4.0f64).max(1e-9);
        } else {
            mu = (mu * 4.0f64).min(1e9);
        }
    }
    s
}
