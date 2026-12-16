//! Wavelength grid, CIE tables, illuminants, colour matrices, Lab and colour difference.

use std::sync::OnceLock;

/// 380 to 780 nm in 5 nm steps (2).
pub const N: usize = 81;
pub type Spec = [f64; N];
pub type V3 = [f64; 3];
pub type M3 = [V3; 3];

/// Linear value of an 18.4% grey card, where (1,1,1) is perfect white in daylight.
pub const MID: f64 = 0.184;

pub fn nm(i: usize) -> f64 {
    380.0 + 5.0 * i as f64
}

pub struct Cie {
    pub cmf: [V3; N],
    pub d50: Spec,
    pub d55: Spec,
    pub d65: Spec,
}

pub fn cie() -> &'static Cie {
    static C: OnceLock<Cie> = OnceLock::new();
    C.get_or_init(|| {
        let mut c = Cie { cmf: [[0.0; 3]; N], d50: [0.0; N], d55: [0.0; N], d65: [0.0; N] };
        let rows = include_str!("../data/spectra.csv").lines().filter(|l| !l.starts_with('#'));
        for (i, l) in rows.enumerate() {
            let v: Vec<f64> = l.split(',').map(|x| x.trim().parse().unwrap()).collect();
            c.cmf[i] = [v[1], v[2], v[3]];
            (c.d50[i], c.d55[i], c.d65[i]) = (v[4], v[5], v[6]);
        }
        c
    })
}

/// Black-body spectrum, scaled to 100 at 560 nm.
pub fn planck(t: f64) -> Spec {
    let f = |l: f64| l.powi(-5) / ((1.438_776_9e7 / (l * t)).exp() - 1.0);
    std::array::from_fn(|i| 100.0 * f(nm(i)) / f(560.0))
}

pub fn illuminant(name: &str) -> Option<Spec> {
    match name {
        "D50" => Some(cie().d50),
        "D55" => Some(cie().d55),
        "D65" => Some(cie().d65),
        k => k.strip_suffix('K')?.parse().ok().filter(|t| (1000.0..20000.0).contains(t)).map(planck),
    }
}

/// XYZ of a light reflected by perfect white, Y = 1.
pub fn white(l: &Spec) -> V3 {
    let mut s = [0.0; 3];
    for i in 0..N {
        for k in 0..3 {
            s[k] += cie().cmf[i][k] * l[i];
        }
    }
    [s[0] / s[1], 1.0, s[2] / s[1]]
}

pub fn apply(m: &M3, v: V3) -> V3 {
    std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

pub fn mul(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

pub fn inv(m: &M3) -> M3 {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a][b] * m[c][d] - m[a][d] * m[c][b];
    let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
    let adj = [
        [c(1, 1, 2, 2), -c(0, 1, 2, 2), c(0, 1, 1, 2)],
        [-c(1, 0, 2, 2), c(0, 0, 2, 2), -c(0, 0, 1, 2)],
        [c(1, 0, 2, 1), -c(0, 0, 2, 1), c(0, 0, 1, 1)],
    ];
    adj.map(|r| r.map(|v| v / det))
}

/// Solve m x = b for a 3x3 system.
pub fn solve(m: &M3, b: V3) -> V3 {
    apply(&inv(m), b)
}

const BRADFORD: M3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];

/// Bradford adaptation from white `a` to white `b`.
pub fn adapt(a: V3, b: V3) -> M3 {
    let (p, q) = (apply(&BRADFORD, a), apply(&BRADFORD, b));
    let d: M3 = std::array::from_fn(|i| std::array::from_fn(|j| if i == j { q[i] / p[i] } else { 0.0 }));
    mul(&inv(&BRADFORD), &mul(&d, &BRADFORD))
}

pub const W65: V3 = [0.95047, 1.0, 1.08883];
pub const REC2020: [[f64; 2]; 3] = [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]];
pub const SRGB: [[f64; 2]; 3] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]];
pub const P3: [[f64; 2]; 3] = [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]];

/// RGB to XYZ for primaries with a D65 white.
pub fn rgb_to_xyz(p: &[[f64; 2]; 3]) -> M3 {
    let m: M3 = std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            let [x, y] = p[c];
            [x / y, 1.0, (1.0 - x - y) / y][r]
        })
    });
    let s = solve(&m, W65);
    std::array::from_fn(|r| std::array::from_fn(|c| m[r][c] * s[c]))
}

/// Scene RGB (Rec.2020, where white is D55 daylight) to XYZ under D55.
pub fn scene_to_xyz55() -> &'static M3 {
    static M: OnceLock<M3> = OnceLock::new();
    M.get_or_init(|| mul(&adapt(W65, white(&cie().d55)), &rgb_to_xyz(&REC2020)))
}

pub const LAB_E: f64 = 216.0 / 24389.0;
pub const LAB_K: f64 = 24389.0 / 27.0;

pub fn lab(xyz: V3, w: V3) -> V3 {
    let f: V3 = std::array::from_fn(|i| {
        let t = xyz[i] / w[i];
        if t > LAB_E { t.cbrt() } else { (LAB_K * t + 16.0) / 116.0 }
    });
    [116.0 * f[1] - 16.0, 500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2])]
}

/// CIEDE2000 colour difference.
pub fn delta_e(a: V3, b: V3) -> f64 {
    let h = |x: V3, g: f64| {
        let ap = x[1] * (1.0 + g);
        let h = x[2].atan2(ap).to_degrees();
        ((ap * ap + x[2] * x[2]).sqrt(), if h < 0.0 { h + 360.0 } else { h })
    };
    let p7 = |c: f64| (c.powi(7) / (c.powi(7) + 25f64.powi(7))).sqrt();
    let cm = ((a[1].hypot(a[2])) + (b[1].hypot(b[2]))) / 2.0;
    let g = 0.5 * (1.0 - p7(cm));
    let ((c1, h1), (c2, h2)) = (h(a, g), h(b, g));
    let mut dh = h2 - h1;
    if dh > 180.0 { dh -= 360.0 } else if dh < -180.0 { dh += 360.0 }
    let (dl, dc) = (b[0] - a[0], c2 - c1);
    let big = 2.0 * (c1 * c2).sqrt() * (dh.to_radians() / 2.0).sin();
    let (lm, cm) = ((a[0] + b[0]) / 2.0, (c1 + c2) / 2.0);
    let mut hm = (h1 + h2) / 2.0;
    if c1 * c2 == 0.0 { hm = h1 + h2 } else if (h1 - h2).abs() > 180.0 { hm += if h1 + h2 < 360.0 { 180.0 } else { -180.0 } }
    let cs = |k: f64, o: f64| (k * hm + o).to_radians().cos();
    let t = 1.0 - 0.17 * cs(1.0, -30.0) + 0.24 * cs(2.0, 0.0) + 0.32 * cs(3.0, 6.0) - 0.20 * cs(4.0, -63.0);
    let l5 = (lm - 50.0).powi(2);
    let (sl, sc, sh) = (1.0 + 0.015 * l5 / (20.0 + l5).sqrt(), 1.0 + 0.045 * cm, 1.0 + 0.015 * cm * t);
    let rt = -2.0 * p7(cm) * (60.0 * (-((hm - 275.0) / 25.0).powi(2)).exp()).to_radians().sin();
    let (x, y, z) = (dl / sl, dc / sc, big / sh);
    (x * x + y * y + z * z + rt * y * z).sqrt()
}
