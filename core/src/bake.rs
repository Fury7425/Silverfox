//! Spectral maths, collapsed into small tables once per film, paper and filter setting (8).

use crate::{
    chemistry::{Lab, develop},
    profile::{Development, Polarity, Profile, Sublayer, TRIM, Viewing},
    render::Filter,
    spectra::*,
    upsample,
};
use rayon::prelude::*;

pub(crate) const STEP: f64 = 0.01;
pub(crate) const LO: f64 = -6.0;
pub(crate) const GRID: usize = 1101; // LO .. +5 around mid grey
pub const STOP: f64 = std::f64::consts::LOG10_2;

/// A curve on a regular grid; beyond its ends the end value holds.
#[derive(Debug, Clone)]
pub struct Curve {
    lo: f32,
    v: Vec<f32>,
}

impl Curve {
    /// On a material's own exposure grid.
    pub(crate) fn of(h0: f64, f: impl Fn(f64) -> f64) -> Curve {
        Curve { lo: (h0 + LO) as f32, v: (0..GRID).map(|i| f(h0 + LO + STEP * i as f64) as f32).collect() }
    }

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
pub(crate) fn cdf(x: f64) -> f64 {
    let z = x.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.5 * z);
    const C: [f64; 10] = [
        0.17087277, -0.82215223, 1.48851587, -1.13520398, 0.27886807, -0.18628806, 0.09678418, 0.37409196, 1.00002368, -1.26551223,
    ];
    let e = t * (-z * z + C.iter().fold(0.0, |a, c| a * t + c)).exp();
    if x >= 0.0 { 1.0 - 0.5 * e } else { 0.5 * e }
}

/// Daylight through a film, against the bare light, as display values.
fn on_table(t: &Spec, space: Space) -> V3 {
    let c = cie();
    let y: f64 = (0..N).map(|l| c.d50[l] * c.cmf[l][1]).sum();
    to_display(space, std::array::from_fn(|k| (0..N).map(|l| t[l] * c.d50[l] * c.cmf[l][k]).sum::<f64>() / y))
}

/// One film or print material with one development, ready for maths.
#[derive(Debug, Clone)]
pub struct Material {
    pub n: usize,
    pub(crate) reversal: bool,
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
    /// Reduced log exposure, after inhibition, to the exposure that gives the same development on a neutral patch.
    pub eff: Vec<Curve>,
    /// Grain variance times pixel area in um^2 (4.5).
    pub grain: Vec<Curve>,
    /// The emulsions of each layer, and its fog and coupler exhaustion, for developing crystal by crystal.
    pub(crate) emulsions: Vec<Vec<Sublayer>>,
    pub(crate) chemistry: Vec<(f64, f64)>,
    balance: Spec,
    /// Luminance of a printed grey card, relative to the blank material.
    pub grey: f64,
}

impl Material {
    /// One of the profile's published developments. `interaction`: 1 is the real film.
    pub fn new(p: &Profile, dev: usize, interaction: f64) -> Result<Material, String> {
        Material::build(p, p.developments.get(dev).ok_or("no such development")?, interaction, interaction > 1.0)
    }

    /// Developed in another bath, time, temperature or agitation than the data sheet's.
    pub fn developed(p: &Profile, lab: &Lab, interaction: f64) -> Result<Material, String> {
        Material::build(p, &develop(p, lab)?, interaction, true)
    }

    /// `unusual`: the layers may act on each other more than the curves allow; give them as much as stays stable.
    fn build(p: &Profile, d: &Development, interaction: f64, unusual: bool) -> Result<Material, String> {
        let n = p.layers.len();
        let h0 = p.h_mid.unwrap_or_else(|| 10.0 / d.ei.or(p.iso).unwrap_or(100.0)).log10();
        let reversal = p.polarity == Polarity::Reversal;
        let spec = |v: &Vec<f64>| -> Spec { std::array::from_fn(|i| v[i]) };
        let subs: Vec<Vec<Sublayer>> = d.layers.iter().map(|l| l.sublayers.clone()).collect();
        let dev_at = |i: usize, h: f64| -> f64 { subs[i].iter().map(|s| s.amount * cdf((h - s.center) / s.width)).sum() };
        // Variance of dye times area. Developed crystals sit at random, and each uses up coupler that its neighbours then lack:
        // dye = full (1 - exp(-c g)) / (1 - exp(-c)) for a developed share g. See noise() in filmprof/crystals.py.
        let var_at = |i: usize, h: f64| -> f64 {
            let (c, fog) = (d.layers[i].exhaustion.max(1e-3), d.layers[i].fog);
            let full = -(-c).exp_m1();
            let base = -(-c * fog).exp_m1() / full;
            let one = |s: &Sublayer| {
                let f = cdf((h - s.center) / s.width);
                // Slide film: the dye comes from the crystals the light left alone.
                let f = if reversal { 1.0 - f } else { f };
                let left = 1.0 - (base + (1.0 - base) * f) * full;
                s.grains_per_um2.map_or(0.0, |r| (s.amount / (1.0 - base) * c / full * left).powi(2) * (-left.ln() / c) / r)
            };
            let trim = &d.layers[i].grain_trim;
            let sum: f64 = subs[i].iter().map(one).sum();
            if trim.is_empty() {
                return sum;
            }
            let t = ((h - h0 + 3.0) * 10.0).clamp(0.0, (TRIM - 1) as f64);
            let j = (t as usize).min(TRIM - 2);
            sum * (trim[j] + (trim[j + 1] - trim[j]) * (t - j as f64))
        };
        let hs: Vec<f64> = (0..GRID).map(|i| h0 + LO + STEP * i as f64).collect();
        let lo = (h0 + LO) as f32;
        let curve = |v: Vec<f64>| Curve { lo, v: v.into_iter().map(|x| x as f32).collect() };
        let neutral: Vec<Vec<f64>> = (0..n).map(|i| hs.iter().map(|h| dev_at(i, *h)).collect()).collect();
        let mut m = [[0.0; 3]; 3];
        let mut eff = Vec::new();
        // A profile that is unstable by itself is refused below.
        let steepest = |i: usize| (1..GRID).map(|q| (0..n).map(|j| p.coupling.matrix[i][j] * (neutral[j][q] - neutral[j][q - 1]) / STEP).sum::<f64>()).fold(0.0, f64::max);
        let limit = if unusual { 0.9 / (0..n).map(steepest).fold(1e-9, f64::max) } else { f64::INFINITY };
        for i in 0..n {
            for j in 0..n {
                m[i][j] = p.coupling.matrix[i][j] * interaction.min(limit);
            }
            // Reduced exposure h' = h - sum(M P). Reading it back the other way, a uniform neutral patch comes out exactly as published.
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
            eff.push(curve(back));
        }
        let grain = (0..n).map(|i| curve(hs.iter().map(|h| var_at(i, *h)).collect())).collect();
        let mut amax = [0.0; 3];
        for i in 0..n {
            amax[i] = subs[i].iter().map(|s| s.amount).sum();
        }
        Ok(Material {
            n,
            reversal,
            reflection: p.view == Viewing::Reflection,
            h0,
            sens: p.layers.iter().map(|l| spec(&l.log_sensitivity).map(|v| 10f64.powf(v))).collect(),
            dye: p.layers.iter().map(|l| spec(&l.dye)).collect(),
            dmin: spec(&p.dmin),
            amax,
            m,
            p: neutral.into_iter().map(curve).collect(),
            eff,
            grain,
            chemistry: d.layers.iter().map(|l| (l.fog, l.exhaustion)).collect(),
            emulsions: subs,
            balance: illuminant(&p.balance_illuminant).ok_or("unknown illuminant")?,
            grey: p.grey_card.unwrap_or_else(y50),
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
        let e = self.effective(h);
        std::array::from_fn(|i| if i < self.n { self.dye_amount(i, self.p[i].at(e[i] as f32)) as f64 } else { 0.0 })
    }

    /// Log exposures of a uniform patch to those at which each layer effectively develops, the others holding it back.
    pub fn effective(&self, h: V3) -> V3 {
        let p0: V3 = std::array::from_fn(|j| if j < self.n { self.p[j].at(h[j] as f32) as f64 } else { 0.0 });
        std::array::from_fn(|i| {
            if i >= self.n {
                return 0.0;
            }
            let red = h[i] - (0..self.n).map(|j| self.m[i][j] * p0[j]).sum::<f64>();
            self.eff[i].at(red as f32) as f64
        })
    }

    /// The film itself on a light table, against the bare light.
    pub fn on_light_table(&self, dyes: V3, space: Space) -> [f32; 3] {
        on_table(&self.transmittance(dyes), space).map(|v| v as f32)
    }

    /// The same as a table, to read quickly.
    pub(crate) fn light_table(&self, space: Space) -> Lut {
        Lut::build(self, [-0.35; 3], self.amax.map(|a| 1.6 * a + 0.6), |t| on_table(t, space))
    }

    fn transmittance(&self, a: V3) -> Spec {
        std::array::from_fn(|l| 10f64.powf(-(self.dmin[l] + (0..self.n).map(|i| a[i] * self.dye[i][l]).sum::<f64>())))
    }

    /// Table A: colour with brightness removed -> layer exposures (4.2). Camera filters are exposure-compensated by the light that still
    /// reaches the layers together, so a red filter on colour film does not flood the red layer to make up for the dark blue one.
    pub fn exposure_table(&self, filter: Filter) -> Vec<[f32; 3]> {
        let f = filter.spectrum();
        let comp = self.sens.iter().map(|s| dot3(s, &self.balance, &f) / dot3(s, &self.balance, &[1.0; N])).sum::<f64>() / self.n as f64;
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
        self.develop(self.card_light(table, light, ev))
    }

    /// Log exposures of a grey card. Uneven where film and light do not match, such as tungsten film in daylight.
    pub fn card_light(&self, table: &[[f32; 3]], light: [f32; 3], ev: f64) -> V3 {
        let e = upsample::lookup(table, light);
        std::array::from_fn(|i| (e[i].max(1e-6) as f64).log10() + self.h0 + STOP * ev)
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

    /// One exposure offset, shared by all layers, that prints `h` as bright as a grey card should be.
    fn common(&self, h: V3, s: V3) -> f64 {
        let (mut lo, mut hi) = (-8.0, 8.0);
        for _ in 0..50 {
            let t = (lo + hi) / 2.0;
            if self.print_xyz(h, s.map(|v| v + t))[1] > self.paper.grey { lo = t } else { hi = t }
        }
        (lo + hi) / 2.0
    }

    /// Log exposure offsets that print the reference grey card as a neutral grey (L* 50, or the print film's laboratory aim); `exposed` is the same card at the chosen
    /// film exposure, for which only brightness is corrected, as a lab does.
    pub fn balance(&self, film: &Material, reference: V3, exposed: V3) -> V3 {
        let h = Self::log_exposure(&self.neutral, &film.transmittance(reference));
        let mut s = [self.common(h, [0.0; 3]); 3];
        if self.paper.n == 3 {
            let goal = lab(self.view.white.map(|w| w * self.paper.grey), self.view.white);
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

/// A table for a graphics card: values at even steps from `low` to `high`, the first layer changing slowest. `size` in each direction; for film
/// of one layer only in the first.
#[derive(Debug, Clone)]
pub struct Cube {
    pub size: usize,
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub rgb: Vec<[f32; 4]>,
}

/// From the film's dyes to the picture, for a graphics card. The last cube holds display values, read between points instead of computed, which
/// near white is off by about 1 CIEDE2000. Good for a live view; exports use `Finish`.
#[derive(Debug, Clone)]
pub enum Positive {
    Slide(Cube),
    Print {
        /// Dyes of the film to log exposure of the paper.
        log: Cube,
        /// Added to it: the colours balanced, or as the bare lamp gives them (see `Finish::positive`).
        balanced: [f32; 3],
        unbalanced: [f32; 3],
        /// First and last exposure of `curve`, which gives the paper's dyes.
        axis: (f32, f32),
        curve: Vec<[f32; 4]>,
        /// Dyes of the paper to display values.
        paper: Cube,
    },
}

/// A table over up to three dye amounts, read with tetrahedral interpolation.
pub struct Lut {
    n: [usize; 3],
    step: [usize; 3],
    lo: [f32; 3],
    scale: [f32; 3],
    data: Vec<[f32; 3]>,
}

const LUT3: usize = 41;
const LUT1: usize = 1025;

impl Lut {
    /// Covers dye amounts `lo` to `hi`. `f` gets the transmittance spectrum of the material at each node.
    fn build(m: &Material, lo: V3, hi: V3, f: impl Fn(&Spec) -> V3 + Sync) -> Lut {
        let n: [usize; 3] = std::array::from_fn(|k| if k >= m.n { 1 } else if m.n == 1 { LUT1 } else { LUT3 });
        let axis = |k: usize| -> Vec<Spec> {
            (0..n[k])
                .map(|i| {
                    let a = if n[k] > 1 { lo[k] + (hi[k] - lo[k]) * i as f64 / (n[k] - 1) as f64 } else { 0.0 };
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
            lo: lo.map(|v| v as f32),
            scale: std::array::from_fn(|k| if n[k] > 1 { ((n[k] - 1) as f64 / (hi[k] - lo[k])) as f32 } else { 0.0 }),
            data,
        }
    }

    /// For a graphics card, each value passed through `f`.
    fn cube(&self, f: impl Fn([f32; 3]) -> [f32; 3] + Sync) -> Cube {
        let high = std::array::from_fn(|k| if self.n[k] > 1 { self.lo[k] + (self.n[k] - 1) as f32 / self.scale[k] } else { self.lo[k] + 1.0 });
        let rgb = self.data.par_iter().map(|v| f(*v)).map(|[r, g, b]| [r, g, b, 0.0]).collect();
        Cube { size: self.n[0], low: self.lo, high, rgb }
    }

    /// Light-table colours for a graphics card, see `Material::light_table`.
    pub(crate) fn colours(&self) -> Cube {
        self.cube(|c| c.map(|v| v.clamp(0.0, 1.0)))
    }

    #[inline]
    pub fn at(&self, a: [f32; 3]) -> [f32; 3] {
        let (mut f, mut p) = ([0f32; 3], 0);
        for k in 0..3 {
            if self.n[k] > 1 {
                let x = ((a[k] - self.lo[k]) * self.scale[k]).clamp(0.0, (self.n[k] - 1) as f32);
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

/// How the final material looks on the screen: table C (dye amounts -> light seen), light seen -> display values, and the direct version the table is tested against.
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
        self.show(self.view.xyz(t))
    }

    /// Display values of light reaching the eye, XYZ relative to D50 white.
    fn show(&self, x: V3) -> V3 {
        let b = self.black;
        let x = std::array::from_fn(|k| (x[k] - b * self.view.white[k]).max(0.0) / (1.0 - b));
        display_with(&self.matrix, x, &self.ok)
    }

    pub fn direct(&self, m: &Material, a: V3) -> V3 {
        self.rgb(&m.transmittance(a))
    }

    /// Dye amounts `lo` to `hi` -> log10 of the XYZ seen, for `show`. Not the display values themselves: pulling colours into the
    /// screen's range bends sharply near white, and reading between table points there was off by up to 1 CIEDE2000.
    fn table(&self, m: &Material, lo: V3, hi: V3) -> Lut {
        Lut::build(m, lo, hi, |t| self.view.xyz(t).map(|v| v.max(1e-30).log10()))
    }
}

/// How far grain may take a pixel past clear film or full dye.
const GRAIN: f64 = 0.2;

/// Everything after the film's dyes: either printing and viewing, or viewing the slide.
pub struct Finish {
    paper: Option<(Lut, Material, [f32; 3])>,
    /// Printing exposures that know only the bare lamp, not the film: what a scanner sees before the orange mask is balanced out.
    unbalanced: [f32; 3],
    /// Dyes of the final material to log10 of the XYZ seen.
    seen: Lut,
    eye: Screen,
}

impl Finish {
    pub fn slide(film: &Material, look: Look) -> Finish {
        let eye = Screen::new(film, look);
        Finish { paper: None, unbalanced: [0.0; 3], seen: eye.table(film, [-GRAIN; 3], film.amax.map(|a| a + GRAIN)), eye }
    }

    /// `offset`: per-layer log exposure of the print.
    pub fn print(film: &Material, pr: Printer, offset: V3, look: Look) -> Finish {
        let table = Lut::build(film, [-GRAIN; 3], film.amax.map(|a| a + GRAIN), |t| Printer::log_exposure(&pr.weight, t));
        let eye = Screen::new(&pr.paper, look);
        let seen = eye.table(&pr.paper, [0.0; 3], pr.paper.amax);
        let lamp = Printer::log_exposure(&pr.weight, &[1.0; N]);
        let n = pr.paper.n;
        let shift = (0..n).map(|j| offset[j] + lamp[j]).sum::<f64>() / n as f64;
        let unbalanced = std::array::from_fn(|j| (shift - lamp[j]) as f32);
        Finish { paper: Some((table, pr.paper, offset.map(|v| v as f32))), unbalanced, seen, eye }
    }

    /// Film dyes to display values.
    #[inline]
    pub fn at(&self, a: [f32; 3]) -> [f32; 3] {
        match &self.paper {
            None => self.show(self.seen.at(a)),
            Some((table, paper, s)) => self.develop_print(paper, s, table.at(a)),
        }
    }

    pub(crate) fn tables(&self) -> Positive {
        let seen = self.seen.cube(|v| self.show(v));
        let Some((table, paper, s)) = &self.paper else { return Positive::Slide(seen) };
        const POINTS: usize = 512;
        let axis = ((paper.h0 - 4.0) as f32, (paper.h0 + 4.0) as f32);
        let dye = |j: usize, h: f32| if j < paper.n { paper.dye_amount(j, paper.p[j].at(h)) } else { 0.0 };
        let curve = (0..POINTS)
            .map(|k| axis.0 + (axis.1 - axis.0) * k as f32 / (POINTS - 1) as f32)
            .map(|h| [dye(0, h), dye(1, h), dye(2, h), 0.0])
            .collect();
        Positive::Print { log: table.cube(|v| v), balanced: *s, unbalanced: self.unbalanced, axis, curve, paper: seen }
    }

    /// The positive on its way: `tune` from the bare lamp's colours (0) to the balanced ones (1), `grown`: share of the paper's dye that is there.
    /// An illustration; how paper develops is not simulated. Slides are positives already.
    pub fn positive(&self, a: [f32; 3], tune: f32, grown: f32) -> [f32; 3] {
        let Some((table, paper, s)) = &self.paper else { return self.at(a) };
        let h = table.at(a);
        let dye = |j: usize| paper.dye_amount(j, paper.p[j].at(h[j] + self.unbalanced[j] + (s[j] - self.unbalanced[j]) * tune));
        self.show(self.seen.at(std::array::from_fn(|j| if j < paper.n { dye(j) * grown } else { 0.0 })))
    }

    fn develop_print(&self, paper: &Material, s: &[f32; 3], h: [f32; 3]) -> [f32; 3] {
        self.show(self.seen.at(std::array::from_fn(|j| if j < paper.n { paper.dye_amount(j, paper.p[j].at(h[j] + s[j])) } else { 0.0 })))
    }

    /// Log10 of XYZ to display values.
    fn show(&self, xyz: [f32; 3]) -> [f32; 3] {
        self.eye.show(xyz.map(|v| 10f64.powf(v as f64))).map(|v| v as f32)
    }

    /// Average light through a patch of dye clouds, from `Clouds::light`, to display values.
    pub fn from_light(&self, light: [f32; 3]) -> [f32; 3] {
        match &self.paper {
            Some((_, paper, s)) => self.develop_print(paper, s, light.map(f32::log10)),
            None => self.eye.show(light.map(f64::from)).map(|v| v as f32),
        }
    }
}

/// Light through separate dye clouds. Between them the film is clear, in them far denser than on average, so light must be added up
/// cell by cell before the paper or the eye gets it.
pub struct Clouds {
    /// Dye amounts to log10 of the paper's exposure or, for slides, of the XYZ seen.
    table: Lut,
}

impl Clouds {
    pub fn new(film: &Material, print: Option<&Printer>, look: Look) -> Clouds {
        let (lo, hi) = ([-0.35; 3], film.amax.map(|a| 1.6 * a + 0.6));
        let table = match print {
            Some(pr) => Lut::build(film, lo, hi, |t| Printer::log_exposure(&pr.weight, t)),
            None => Screen::new(film, look).table(film, lo, hi),
        };
        Clouds { table }
    }

    #[inline]
    pub fn light(&self, dyes: [f32; 3]) -> [f32; 3] {
        self.table.at(dyes).map(|v| (v * std::f32::consts::LN_10).exp())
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
