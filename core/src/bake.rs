//! Spectral maths, collapsed into small tables once per film, paper and filter setting (8).

use crate::{
    profile::{Polarity, Profile, Sublayer, Viewing},
    render::Filter,
    spectra::*,
    upsample,
};
use rayon::prelude::*;

const STEP: f64 = 0.01;
const LO: f64 = -6.0;
const GRID: usize = 1101; // LO .. +5 around mid grey
pub const STOP: f64 = std::f64::consts::LOG10_2;

/// A curve on a regular grid; beyond its ends the end value holds.
#[derive(Debug, Clone)]
pub struct Curve {
    lo: f32,
    v: Vec<f32>,
}

impl Curve {
    #[inline]
    pub fn at(&self, x: f32) -> f32 {
        let t = ((x - self.lo) * (1.0 / STEP as f32)).max(0.0);
        let i = t as usize;
        if i + 1 >= self.v.len() {
            return self.v[self.v.len() - 1];
        }
        self.v[i] + (self.v[i + 1] - self.v[i]) * (t - i as f32)
    }
}

/// Normal cumulative distribution (Numerical Recipes erfc fit, error below 1.2e-7).
fn cdf(x: f64) -> f64 {
    let z = x.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.5 * z);
    const C: [f64; 10] = [
        0.17087277, -0.82215223, 1.48851587, -1.13520398, 0.27886807, -0.18628806, 0.09678418, 0.37409196, 1.00002368, -1.26551223,
    ];
    let e = t * (-z * z + C.iter().fold(0.0, |a, c| a * t + c)).exp();
    if x >= 0.0 { 1.0 - 0.5 * e } else { 0.5 * e }
}

/// One film or print material with one development, ready for maths.
#[derive(Debug, Clone)]
pub struct Material {
    pub n: usize,
    reversal: bool,
    reflection: bool,
    /// Log exposure of mid grey.
    pub h0: f64,
    sens: Vec<Spec>,
    dye: Vec<Spec>,
    dmin: Spec,
    pub amax: [f64; 3],
    /// How strongly layer j's development holds back layer i (4.4).
    pub m: [[f64; 3]; 3],
    /// Published development on a neutral patch.
    pub p: Vec<Curve>,
    /// The same without inhibition, against reduced log exposure.
    pub g: Vec<Curve>,
    /// Grain variance times pixel area in um^2, against reduced log exposure (4.5).
    pub grain: Vec<Curve>,
    balance: Spec,
}

impl Material {
    /// `push`: approximate extra development in stops, 15% more contrast each. `interaction`: 1 is the real film.
    pub fn new(p: &Profile, dev: usize, push: f64, interaction: f64) -> Result<Material, String> {
        let d = p.developments.get(dev).ok_or("no such development")?;
        let n = p.layers.len();
        let h0 = p.h_mid.unwrap_or_else(|| 10.0 / d.ei.or(p.iso).unwrap_or(100.0)).log10();
        let k = 1.15f64.powf(push);
        let u = p.grain.map_or(0.0, |g| g.uniformity);
        let spec = |v: &Vec<f64>| -> Spec { std::array::from_fn(|i| v[i]) };
        let subs: Vec<Vec<Sublayer>> = d
            .layers
            .iter()
            .map(|l| l.sublayers.iter().map(|s| Sublayer { center: h0 + (s.center - h0) / k, width: s.width / k, ..*s }).collect())
            .collect();
        let dev_at = |i: usize, h: f64| -> f64 { subs[i].iter().map(|s| s.amount * cdf((h - s.center) / s.width)).sum() };
        let var_at = |i: usize, h: f64| -> f64 {
            let one = |s: &Sublayer| {
                let f = cdf((h - s.center) / s.width);
                s.grains_per_um2.map_or(0.0, |r| s.amount * s.amount * f * (1.0 - u * f) / r)
            };
            subs[i].iter().map(one).sum()
        };
        let hs: Vec<f64> = (0..GRID).map(|i| h0 + LO + STEP * i as f64).collect();
        let lo = (h0 + LO) as f32;
        let curve = |v: Vec<f64>| Curve { lo, v: v.into_iter().map(|x| x as f32).collect() };
        let neutral: Vec<Vec<f64>> = (0..n).map(|i| hs.iter().map(|h| dev_at(i, *h)).collect()).collect();
        let mut m = [[0.0; 3]; 3];
        let (mut g, mut grain) = (Vec::new(), Vec::new());
        for i in 0..n {
            for j in 0..n {
                m[i][j] = p.coupling.matrix[i][j] * interaction;
            }
            // Reduced exposure h' = h - sum(M P). Because g(h') = P(h), a uniform neutral patch comes out exactly as published.
            let red: Vec<f64> = (0..GRID).map(|q| hs[q] - (0..n).map(|j| m[i][j] * neutral[j][q]).sum::<f64>()).collect();
            if red.windows(2).any(|w| w[1] <= w[0]) {
                return Err(format!("{} / {}: layer interaction too strong for the curve slope", p.id, d.name));
            }
            let mut q = 0;
            let back: Vec<f64> = hs
                .iter()
                .map(|x| {
                    while q + 2 < GRID && red[q + 1] < *x {
                        q += 1;
                    }
                    hs[q] + STEP * (x - red[q]) / (red[q + 1] - red[q])
                })
                .collect();
            g.push(curve(back.iter().map(|h| dev_at(i, *h)).collect()));
            grain.push(curve(back.iter().map(|h| var_at(i, *h)).collect()));
        }
        let mut amax = [0.0; 3];
        for i in 0..n {
            amax[i] = subs[i].iter().map(|s| s.amount).sum();
        }
        Ok(Material {
            n,
            reversal: p.polarity == Polarity::Reversal,
            reflection: p.view == Viewing::Reflection,
            h0,
            sens: p.layers.iter().map(|l| spec(&l.log_sensitivity).map(|v| 10f64.powf(v))).collect(),
            dye: p.layers.iter().map(|l| spec(&l.dye)).collect(),
            dmin: spec(&p.dmin),
            amax,
            m,
            p: neutral.into_iter().map(curve).collect(),
            g,
            grain,
            balance: illuminant(&p.balance_illuminant).ok_or("unknown illuminant")?,
        })
    }

    /// Development to dye: reversal film turns the silver that was *not* developed into dye.
    #[inline]
    pub fn dye_amount(&self, i: usize, p: f32) -> f32 {
        let a = self.amax[i] as f32;
        let p = p.clamp(0.0, a);
        if self.reversal { a - p } else { p }
    }

    /// Log exposures of a uniform patch to dye amounts, layer interaction included.
    pub fn develop(&self, h: V3) -> V3 {
        let p0: V3 = std::array::from_fn(|j| if j < self.n { self.p[j].at(h[j] as f32) as f64 } else { 0.0 });
        std::array::from_fn(|i| {
            if i >= self.n {
                return 0.0;
            }
            let red = h[i] - (0..self.n).map(|j| self.m[i][j] * p0[j]).sum::<f64>();
            self.dye_amount(i, self.g[i].at(red as f32)) as f64
        })
    }

    fn transmittance(&self, a: V3) -> Spec {
        std::array::from_fn(|l| 10f64.powf(-(self.dmin[l] + (0..self.n).map(|i| a[i] * self.dye[i][l]).sum::<f64>())))
    }

    /// Table A: colour with brightness removed -> layer exposures (4.2). Camera filters are exposure-compensated.
    pub fn exposure_table(&self, filter: Filter) -> Vec<[f32; 3]> {
        let f = filter.spectrum();
        let comp = self.sens.iter().map(|s| (dot3(s, &self.balance, &f) / dot3(s, &self.balance, &[1.0; N])).ln()).sum::<f64>();
        let comp = (comp / self.n as f64).exp();
        let w: Vec<Spec> = self
            .sens
            .iter()
            .map(|s| {
                let norm = 2.0 / (dot3(s, &self.balance, &[1.0; N]) * comp);
                std::array::from_fn(|l| s[l] * cie().d55[l] * f[l] * norm)
            })
            .collect();
        let expose = |r: &[f32; N]| -> [f32; 3] { std::array::from_fn(|i| w.get(i).map_or(0.0, |w| (0..N).map(|l| w[l] * r[l] as f64).sum::<f64>() as f32)) };
        upsample::table().par_iter().map(expose).collect()
    }

    /// Dyes of an 18.4% grey card lit by `light` (scene RGB), `ev` stops over.
    pub fn grey_card(&self, table: &[[f32; 3]], light: [f32; 3], ev: f64) -> V3 {
        let e = upsample::lookup(table, light);
        self.develop(std::array::from_fn(|i| (e[i].max(1e-6) as f64).log10() + self.h0 + STOP * ev))
    }
}

fn dot3(a: &Spec, b: &Spec, c: &Spec) -> f64 {
    (0..N).map(|i| a[i] * b[i] * c[i]).sum()
}

/// Enlarger light through yellow and magenta filters, in Kodak CC units (4.7).
fn lamp(y: f64, m: f64) -> Spec {
    let p = planck(3200.0);
    let edge = |x: f64| 1.0 / (1.0 + (-x / 2.5).exp());
    let band = |l: f64, a: f64, b: f64| edge(l - a) * edge(b - l);
    std::array::from_fn(|i| p[i] * 10f64.powf(-(y * band(nm(i), 400.0, 500.0) + m * band(nm(i), 500.0, 600.0)) / 100.0))
}

/// Kodak's recommended first filter pack for Endura paper. User controls are offsets from it.
const PACK: (f64, f64) = (55.0, 65.0);

/// How a finished film or print is looked at.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// Share of white added by stray viewing light.
    pub glare: f64,
    /// 0 keeps the material's real black, 1 maps it to screen black.
    pub black: f64,
    pub space: Space,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Space {
    Srgb,
    DisplayP3,
}

impl Space {
    pub fn primaries(self) -> &'static [[f64; 2]; 3] {
        match self {
            Space::Srgb => &SRGB,
            Space::DisplayP3 => &P3,
        }
    }
}

/// Light from the finished material under D50, relative to its own clear white (4.8).
struct Viewer {
    weight: [Spec; 3],
    glare: f64,
    white: V3,
}

impl Viewer {
    fn new(m: &Material, glare: f64) -> Viewer {
        let clear = m.transmittance([0.0; 3]);
        let c = cie();
        let sum: V3 = std::array::from_fn(|k| (0..N).map(|l| clear[l] * c.d50[l] * c.cmf[l][k]).sum());
        let white = white(&c.d50);
        let weight = std::array::from_fn(|k| std::array::from_fn(|l| c.d50[l] * c.cmf[l][k] / sum[k]));
        Viewer { weight, glare: if m.reflection { glare } else { 0.0 }, white }
    }

    fn xyz(&self, t: &Spec) -> V3 {
        std::array::from_fn(|k| {
            let v: f64 = (0..N).map(|l| t[l] * self.weight[k][l]).sum();
            (v * (1.0 - self.glare) + self.glare) * self.white[k]
        })
    }
}

/// Luminance of L* 50.
fn y50() -> f64 {
    (66.0f64 / 116.0).powi(3)
}

/// Printing from one film onto one material.
pub struct Printer {
    paper: Material,
    /// Sensitivity times lamp, scaled so the reference grey card gives log exposure 0 in every layer.
    weight: Vec<Spec>,
    /// The same under the standard pack, used to find the balance.
    neutral: Vec<Spec>,
    view: Viewer,
}

impl Printer {
    /// `y`, `m`: filter change in CC from the neutral pack.
    pub fn new(film: &Material, paper: Material, y: f64, m: f64, glare: f64) -> Printer {
        // The profiles' paper curves are already centred on a printed mid grey, so the sheet's link between its two graphs
        // (o_j in 4.7) is not needed: exposures are measured relative to the film's own mid grey.
        let mid = film.transmittance(film.develop([film.h0; 3]));
        let std = lamp(PACK.0, PACK.1);
        let pack = lamp(PACK.0 + y, PACK.1 + m);
        let scaled = |l: &Spec| -> Vec<Spec> {
            paper.sens.iter().map(|s| std::array::from_fn(|i| s[i] * l[i] / dot3(s, &std, &mid))).collect()
        };
        let (weight, neutral) = (scaled(&pack), scaled(&std));
        let view = Viewer::new(&paper, glare);
        Printer { paper, weight, neutral, view }
    }

    fn log_exposure(w: &[Spec], t: &Spec) -> V3 {
        std::array::from_fn(|j| w.get(j).map_or(0.0, |w| (0..N).map(|l| w[l] * t[l]).sum::<f64>().max(1e-30).log10()))
    }

    fn print_xyz(&self, h: V3, s: V3) -> V3 {
        let a = std::array::from_fn(|j| if j < self.paper.n { self.paper.dye_amount(j, self.paper.p[j].at((h[j] + s[j]) as f32)) as f64 } else { 0.0 });
        self.view.xyz(&self.paper.transmittance(a))
    }

    /// One exposure offset, shared by all layers, that prints `h` at L* 50.
    fn common(&self, h: V3, s: V3) -> f64 {
        let (mut lo, mut hi) = (-8.0, 8.0);
        for _ in 0..50 {
            let t = (lo + hi) / 2.0;
            if self.print_xyz(h, s.map(|v| v + t))[1] > y50() { lo = t } else { hi = t }
        }
        (lo + hi) / 2.0
    }

    /// Log exposure offsets that print the reference grey card as a neutral L* 50; `exposed` is the same card at the chosen
    /// film exposure, for which only brightness is corrected, as a lab does.
    pub fn balance(&self, film: &Material, reference: V3, exposed: V3) -> V3 {
        let h = Self::log_exposure(&self.neutral, &film.transmittance(reference));
        let mut s = [self.common(h, [0.0; 3]); 3];
        if self.paper.n == 3 {
            let goal = lab(self.view.white.map(|w| w * y50()), self.view.white);
            let miss = |s: V3| {
                let l = lab(self.print_xyz(h, s), self.view.white);
                [l[0] - goal[0], l[1] - goal[1], l[2] - goal[2]]
            };
            for _ in 0..40 {
                let r = miss(s);
                const D: f64 = 0.005;
                let col: [V3; 3] = std::array::from_fn(|k| {
                    let (mut a, mut b) = (s, s);
                    (a[k], b[k]) = (a[k] + D, b[k] - D);
                    let (a, b) = (miss(a), miss(b));
                    std::array::from_fn(|i| (a[i] - b[i]) / (2.0 * D))
                });
                let jac: M3 = std::array::from_fn(|i| std::array::from_fn(|k| col[k][i]));
                let step = solve(&jac, r);
                if step.iter().any(|v| !v.is_finite()) {
                    break; // beyond the paper's range: keep the best brightness match
                }
                s = std::array::from_fn(|k| s[k] - step[k].clamp(-0.2, 0.2));
                if step.iter().all(|v| v.abs() < 1e-6) {
                    break;
                }
            }
        }
        let h2 = Self::log_exposure(&self.neutral, &film.transmittance(exposed));
        let t = self.common(h2, s);
        s.map(|v| v + t)
    }
}

/// A table over up to three dye amounts, read with tetrahedral interpolation.
pub struct Lut {
    n: [usize; 3],
    step: [usize; 3],
    scale: [f32; 3],
    data: Vec<[f32; 3]>,
}

const LUT3: usize = 41;
const LUT1: usize = 1025;

impl Lut {
    /// `f` gets the transmittance spectrum of the material at each node.
    fn build(m: &Material, f: impl Fn(&Spec) -> V3 + Sync) -> Lut {
        let n: [usize; 3] = std::array::from_fn(|k| if k >= m.n { 1 } else if m.n == 1 { LUT1 } else { LUT3 });
        let axis = |k: usize| -> Vec<Spec> {
            (0..n[k])
                .map(|i| {
                    let a = if n[k] > 1 { m.amax[k] * i as f64 / (n[k] - 1) as f64 } else { 0.0 };
                    std::array::from_fn(|l| 10f64.powf(-a * m.dye.get(k).map_or(0.0, |d| d[l])))
                })
                .collect()
        };
        let (ax, ay, az) = (axis(0), axis(1), axis(2));
        let clear = m.transmittance([0.0; 3]);
        let data = (0..n[0] * n[1] * n[2])
            .into_par_iter()
            .map(|i| {
                let (x, y, z) = (&ax[i / (n[1] * n[2])], &ay[i / n[2] % n[1]], &az[i % n[2]]);
                f(&std::array::from_fn(|l| clear[l] * x[l] * y[l] * z[l])).map(|v| v as f32)
            })
            .collect();
        Lut {
            n,
            step: [n[1] * n[2], if n[1] > 1 { n[2] } else { 0 }, if n[2] > 1 { 1 } else { 0 }],
            scale: std::array::from_fn(|k| if n[k] > 1 { (n[k] - 1) as f32 / m.amax[k] as f32 } else { 0.0 }),
            data,
        }
    }

    #[inline]
    pub fn at(&self, a: [f32; 3]) -> [f32; 3] {
        let (mut f, mut p) = ([0f32; 3], 0);
        for k in 0..3 {
            if self.n[k] > 1 {
                let x = (a[k] * self.scale[k]).clamp(0.0, (self.n[k] - 1) as f32);
                let i = (x as usize).min(self.n[k] - 2);
                f[k] = x - i as f32;
                p += i * self.step[k];
            }
        }
        // Walk from the cell's low corner to its high corner along the axes in order of decreasing fraction.
        let mut o = [0usize, 1, 2];
        if f[o[0]] < f[o[1]] { o.swap(0, 1) }
        if f[o[1]] < f[o[2]] { o.swap(1, 2) }
        if f[o[0]] < f[o[1]] { o.swap(0, 1) }
        let w = [1.0 - f[o[0]], f[o[0]] - f[o[1]], f[o[1]] - f[o[2]], f[o[2]]];
        let mut out = [0f32; 3];
        for s in 0..4 {
            if s > 0 {
                p += self.step[o[s - 1]];
            }
            let d = &self.data[p];
            for k in 0..3 {
                out[k] += w[s] * d[k];
            }
        }
        out
    }
}

/// XYZ under D50 to encoded display values. Colours the screen cannot show lose chroma at constant Oklab lightness.
pub fn to_display(space: Space, xyz: V3) -> V3 {
    let m = mul(&inv(&rgb_to_xyz(space.primaries())), &adapt(white(&cie().d50), W65));
    display_with(&m, xyz, &oklab_matrices(space))
}

struct OkLab {
    to_lms: M3,
    from_lms: M3,
}

/// Oklab is defined on XYZ D65; chain it with the display primaries.
fn oklab_matrices(space: Space) -> OkLab {
    const XYZ_LMS: M3 = [
        [0.8189330101, 0.3618667424, -0.1288597137],
        [0.0329845436, 0.9293118715, 0.0361456387],
        [0.0482003018, 0.2643662691, 0.6338517070],
    ];
    let to_lms = mul(&XYZ_LMS, &rgb_to_xyz(space.primaries()));
    OkLab { to_lms, from_lms: inv(&to_lms) }
}

const LMS_LAB: M3 =
    [[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]];

fn display_with(m: &M3, xyz: V3, ok: &OkLab) -> V3 {
    let rgb = apply(m, xyz);
    let inside = |c: &V3| c.iter().all(|v| (-1e-6..=1.000001).contains(v));
    let rgb = if inside(&rgb) {
        rgb
    } else {
        let lab = apply(&LMS_LAB, apply(&ok.to_lms, rgb).map(f64::cbrt));
        let back = inv(&LMS_LAB);
        let l = lab[0].clamp(0.0, 1.0);
        let at = |k: f64| apply(&ok.from_lms, apply(&back, [l, lab[1] * k, lab[2] * k]).map(|v| v * v * v));
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..20 {
            let k = (lo + hi) / 2.0;
            if inside(&at(k)) { lo = k } else { hi = k }
        }
        at(lo)
    };
    rgb.map(|v| encode(v.clamp(0.0, 1.0)))
}

/// sRGB transfer curve, also used by Display P3.
pub fn encode(v: f64) -> f64 {
    if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

pub fn decode(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// Table C, dye amounts of the final material -> display values, plus the direct version it is tested against.
pub struct Screen {
    view: Viewer,
    black: f64,
    matrix: M3,
    ok: OkLab,
}

impl Screen {
    pub fn new(m: &Material, look: Look) -> Screen {
        let view = Viewer::new(m, look.glare);
        let darkest = view.xyz(&m.transmittance(m.amax))[1];
        let matrix = mul(&inv(&rgb_to_xyz(look.space.primaries())), &adapt(view.white, W65));
        Screen { view, black: (look.black * darkest).min(0.5), matrix, ok: oklab_matrices(look.space) }
    }

    fn rgb(&self, t: &Spec) -> V3 {
        let x = self.view.xyz(t);
        let b = self.black;
        let x = std::array::from_fn(|k| (x[k] - b * self.view.white[k]).max(0.0) / (1.0 - b));
        display_with(&self.matrix, x, &self.ok)
    }

    pub fn direct(&self, m: &Material, a: V3) -> V3 {
        self.rgb(&m.transmittance(a))
    }

    pub fn table(&self, m: &Material) -> Lut {
        Lut::build(m, |t| self.rgb(t))
    }
}

/// Everything after the film's dyes: either printing and viewing, or viewing the slide.
pub struct Finish {
    pub paper: Option<(Lut, Material, [f32; 3])>,
    pub screen: Lut,
}

impl Finish {
    pub fn slide(film: &Material, look: Look) -> Finish {
        Finish { paper: None, screen: Screen::new(film, look).table(film) }
    }

    /// `offset`: per-layer log exposure of the print.
    pub fn print(film: &Material, pr: Printer, offset: V3, look: Look) -> Finish {
        let table = Lut::build(film, |t| Printer::log_exposure(&pr.weight, t));
        let screen = Screen::new(&pr.paper, look).table(&pr.paper);
        Finish { paper: Some((table, pr.paper, offset.map(|v| v as f32))), screen }
    }

    /// Film dyes to display values.
    #[inline]
    pub fn at(&self, a: [f32; 3]) -> [f32; 3] {
        match &self.paper {
            None => self.screen.at(a),
            Some((table, paper, s)) => {
                let h = table.at(a);
                self.screen.at(std::array::from_fn(|j| if j < paper.n { paper.dye_amount(j, paper.p[j].at(h[j] + s[j])) } else { 0.0 }))
            }
        }
    }
}

/// Direct spectral version of `Finish::at`, slow, for tests.
pub fn finish_direct(film: &Material, print: Option<(&Printer, V3)>, look: Look, a: V3) -> V3 {
    match print {
        None => Screen::new(film, look).direct(film, a),
        Some((pr, s)) => {
            let h = Printer::log_exposure(&pr.weight, &film.transmittance(a));
            let q = std::array::from_fn(|j| if j < pr.paper.n { pr.paper.dye_amount(j, pr.paper.p[j].at((h[j] + s[j]) as f32)) as f64 } else { 0.0 });
            Screen::new(&pr.paper, look).direct(&pr.paper, q)
        }
    }
}

/// Halation ring kernel as three non-negative Gaussians (4.3): (weight, sigma in um).
pub fn halation_kernel(thickness_um: f64, index: f64) -> [(f64, f64); 3] {
    const M: usize = 4800;
    const SIG: [f64; 3] = [0.45, 0.9, 2.0]; // in units of 2 t
    let x = |i: usize| 12.0 * (i + 1) as f64 / M as f64;
    // Enclosed energy of the physical kernel.
    let mut e: Vec<f64> = Vec::with_capacity(M);
    let mut sum = 0.0;
    for i in 0..M {
        let (c1, s1) = (x(i).atan().cos(), index * x(i).atan().sin());
        let refl = if s1 >= 1.0 {
            1.0
        } else {
            let c2 = (1.0 - s1 * s1).sqrt();
            let (rs, rp) = ((index * c1 - c2) / (index * c1 + c2), (c1 - index * c2) / (c1 + index * c2));
            (rs * rs + rp * rp) / 2.0
        };
        sum += refl * x(i) / (1.0 + x(i) * x(i)).powi(2);
        e.push(sum);
    }
    let rows: Vec<[f64; 4]> = (0..M)
        .step_by(12)
        .map(|i| std::array::from_fn(|k| if k < 3 { 1.0 - (-x(i) * x(i) / (2.0 * SIG[k] * SIG[k])).exp() } else { e[i] / sum }))
        .collect();
    // Least squares with weights adding up to 1: search the simplex, then refine.
    let cost = |a: f64, b: f64| -> f64 { rows.iter().map(|g| (a * g[0] + b * g[1] + (1.0 - a - b) * g[2] - g[3]).powi(2)).sum() };
    let (mut best, mut at, mut step) = (f64::MAX, (0.3, 0.3), 0.1);
    for _ in 0..6 {
        let c = at;
        for p in -10..=10 {
            for q in -10..=10 {
                let (a, b) = (c.0 + step * p as f64, c.1 + step * q as f64);
                if a >= 0.0 && b >= 0.0 && a + b <= 1.0 {
                    let v = cost(a, b);
                    if v < best {
                        (best, at) = (v, (a, b));
                    }
                }
            }
        }
        step /= 5.0;
    }
    let u = 2.0 * thickness_um;
    [(at.0, SIG[0] * u), (at.1, SIG[1] * u), (1.0 - at.0 - at.1, SIG[2] * u)]
}
