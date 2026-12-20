//! Developing the film (4.4): time, temperature, agitation and developer change how many crystals develop, and how far.
//! The same law as filmprof/chemistry.py, which fits and tests it against Kodak's published curves:
//!
//! 1. A crystal starts to develop at a random moment. The rate grows with the photons it caught: (photons / 6.5) ^ order.
//!    Crystals that caught none start too, at a small fog rate. So longer development raises speed and fog.
//! 2. Once started it turns to silver, ever slower as it is used up: 1 - (1 - t / life)^2. So longer development raises contrast.
//! 3. In colour film the oxidised developer makes dye, and crystals close together run short of the same coupler.
//! 4. Temperature, agitation and developer set the speed of the clock.

use crate::{
    bake::cdf,
    profile::{Bath, DevLayer, Development, Polarity, Profile, Sublayer},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Agitation {
    /// Once a minute.
    Gentle,
    /// Every 30 seconds, as the published times assume.
    #[default]
    Normal,
    /// Rotary processor.
    Continuous,
}

impl Agitation {
    /// Speed of the clock: Kodak's small- against large-tank times, and Ilford's "up to 15 % less time" for continuous agitation.
    fn speed(self) -> f64 {
        match self {
            Agitation::Gentle => 0.87,
            Agitation::Normal => 1.0,
            Agitation::Continuous => 1.18,
        }
    }
}

/// How the user develops the film. The default is what the film's data sheet asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lab {
    /// Developer, counted from 0 in the film's `baths`.
    pub bath: usize,
    /// None: the published time and temperature.
    pub minutes: Option<f64>,
    pub celsius: Option<f64>,
    pub agitation: Agitation,
}

impl Lab {
    /// Nothing changed: the published curve applies as it is.
    pub fn by_the_book(&self) -> bool {
        self.minutes.is_none() && self.celsius.is_none() && self.agitation == Agitation::Normal
    }

    /// Development in normal times, and how much faster fog forms than that clock runs.
    pub fn clock(&self, b: &Bath) -> Result<(f64, f64), String> {
        let (t, c) = (self.minutes.unwrap_or(b.minutes), self.celsius.unwrap_or(b.celsius));
        if !(0.1..=600.0).contains(&t) || !(5.0..=60.0).contains(&c) {
            return Err("development must take 0.1 to 600 minutes at 5 to 60 C".into());
        }
        let faster = |energy: f64| (energy * 1000.0 / 8.314 * (1.0 / (b.celsius + 273.15) - 1.0 / (c + 273.15))).exp();
        let u = (t * faster(b.energy) * self.agitation.speed() - b.lag) / (b.minutes - b.lag);
        Ok((u.clamp(0.05, 6.0), faster(b.fog_energy)))
    }
}

/// The film's normal development, done the user's way.
pub fn develop(p: &Profile, lab: &Lab) -> Result<Development, String> {
    let b = p.baths.get(lab.bath).ok_or_else(|| format!("{} has no developer number {}", p.name, lab.bath))?;
    let normal = p.developments.first().ok_or("no developments")?;
    let (u, hot) = lab.clock(b)?;
    let how = change(b, u, hot);
    let layer = |l: &DevLayer| {
        let mut out = l.clone();
        for s in &mut out.sublayers {
            if p.polarity == Polarity::Reversal {
                // The first developer runs until all exposed crystals are used up. Only its speed changes; what it leaves makes the dye.
                *s = Sublayer { center: s.center + how.shift, width: s.width * how.width, ..*s };
            } else {
                let e = emulsion(s.width, l.exhaustion, l.fog, &how);
                *s = Sublayer { amount: s.amount * e.dye, center: s.center + e.shift, width: s.width * e.width, ..*s };
                out.fog = e.fog;
                out.exhaustion = if l.exhaustion > 0.0 { e.exhaustion } else { 0.0 };
            }
        }
        out
    };
    Ok(Development { layers: normal.layers.iter().map(layer).collect(), ..normal.clone() })
}

/// How an emulsion differs from normal development.
struct Change {
    /// Factor on the silver each crystal gives.
    silver: f64,
    /// Of its centre, in log exposure.
    shift: f64,
    width: f64,
    /// Added fog, as a share of the normal silver.
    fog: f64,
}

fn change(b: &Bath, u: f64, hot: f64) -> Change {
    let (a, n) = (remembered(b, u, hot), remembered(b, 1.0, 1.0));
    Change { silver: a.0 / n.0, shift: a.1 - n.1, width: a.2 / n.2, fog: (a.3 - n.3) / n.0 }
}

/// Photons at which half the crystals have started after one normal development.
pub(crate) const KNEE: f64 = 6.5;
const PHOTONS: usize = 600;
const LIGHT: usize = 126;

/// Log10 photons per crystal at step `i`.
fn light(i: usize) -> f64 {
    -1.6 + 5.0 * i as f64 / (LIGHT - 1) as f64
}

/// Share of crystals that caught each number of photons, for each step of `light`. Crystals of one emulsion vary in size by 30 %.
fn caught() -> &'static Vec<Vec<f64>> {
    static TABLE: OnceLock<Vec<Vec<f64>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let spread = (1.0f64 + 0.09).ln().sqrt();
        let x: Vec<f64> = (0..17).map(|i| -3.2 + 0.4 * i as f64).collect();
        let w: Vec<f64> = x.iter().map(|x| (-x * x / 2.0).exp()).collect();
        let total: f64 = w.iter().sum();
        let mean: f64 = x.iter().zip(&w).map(|(x, w)| (2.0 * spread * x).exp() * w).sum::<f64>() / total;
        (0..LIGHT)
            .map(|i| {
                let mut row = vec![0.0; PHOTONS];
                for (x, w) in x.iter().zip(&w) {
                    let m = 10f64.powf(light(i)) * (2.0 * spread * x).exp() / mean;
                    let mut log = -m;
                    for (k, r) in row.iter_mut().enumerate() {
                        if k > 0 {
                            log += (m / k as f64).ln();
                        }
                        *r += log.exp() * w / total;
                    }
                }
                row
            })
            .collect()
    })
}

/// `response`, which takes milliseconds, kept for the next time the same is asked: a slider changes one thing and asks for the rest again.
pub(crate) fn remembered(b: &Bath, u: f64, hot: f64) -> (f64, f64, f64, f64) {
    static KEPT: Mutex<BTreeMap<[u64; 5], (f64, f64, f64, f64)>> = Mutex::new(BTreeMap::new());
    let key = [u, hot, b.fog, b.order, b.life].map(f64::to_bits);
    let kept = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = kept().get(&key) {
        return *v;
    }
    let v = response(b, u, hot);
    let mut all = kept();
    if all.len() > 2000 {
        all.clear();
    }
    all.insert(key, v);
    v
}

/// One emulsion after `u` normal times, as a normal curve against log photons: height, centre, width; and the height of its fog.
fn response(b: &Bath, u: f64, hot: f64) -> (f64, f64, f64, f64) {
    const STEPS: usize = 400;
    let d = u / STEPS as f64;
    let silver: Vec<f64> = (0..PHOTONS)
        .map(|k| {
            let rate = b.fog * hot + (k as f64 / KNEE).powf(b.order) * std::f64::consts::LN_2;
            (0..STEPS)
                .map(|i| {
                    let t = i as f64 * d;
                    let started = (-rate * t).exp() - (-rate * (t + d)).exp();
                    started * (1.0 - (1.0 - (u - t - d / 2.0) / b.life).clamp(0.0, 1.0).powi(2))
                })
                .sum()
        })
        .collect();
    let (base, top) = (silver[0], silver[PHOTONS - 1]);
    let f: Vec<f64> = caught().iter().map(|row| (row.iter().zip(&silver).map(|(p, s)| p * s).sum::<f64>() + (1.0 - row.iter().sum::<f64>()) * top - base) / (top - base)).collect();
    let x: Vec<f64> = (0..LIGHT).map(light).collect();
    let [lo, mid, hi] = quantiles(&f, &x);
    (top - base, mid, (hi - lo) / 2.0, base)
}

/// Where a rising curve `y(x)` passes 16, 50 and 84 %.
fn quantiles(y: &[f64], x: &[f64]) -> [f64; 3] {
    [0.1587, 0.5, 0.8413].map(|q| read(q, y, x))
}

/// Linear reading of y at `q`, with `x` rising; the ends are held.
fn read(q: f64, x: &[f64], y: &[f64]) -> f64 {
    let k = x.partition_point(|v| *v <= q);
    if k == 0 {
        return y[0];
    }
    if k == x.len() {
        return y[k - 1];
    }
    y[k - 1] + (y[k] - y[k - 1]) * (q - x[k - 1]) / (x[k] - x[k - 1]).max(1e-300)
}

struct Grown {
    dye: f64,
    shift: f64,
    width: f64,
    fog: f64,
    exhaustion: f64,
}

/// One emulsion with a normal dye curve of this width, developed differently. A crystal that develops further grows its cloud into fresh
/// coupler, so dye goes up with silver; only more clouds compete for it.
fn emulsion(width: f64, exhaustion: f64, fog: f64, how: &Change) -> Grown {
    const N: usize = 321;
    let extra = how.fog / how.silver;
    let c = exhaustion.max(1e-3);
    let k = -(-c).exp_m1();
    let base = -(-c * fog).exp_m1() / k;
    let h: Vec<f64> = (0..N).map(|i| (-4.0 + 8.0 * i as f64 / (N - 1) as f64) * width * 1.4).collect();
    let grown: Vec<f64> = h.iter().map(|h| -(-(base + (1.0 - base) * cdf(h / width)) * k).ln_1p() / c).collect();
    let dye: Vec<f64> = h.iter().map(|x| -(-c * (read((x - how.shift) / how.width, &h, &grown) + extra).max(0.0)).exp_m1() / k).collect();
    let (d0, d1) = (dye[0], dye[N - 1]);
    let y: Vec<f64> = dye.iter().map(|d| (d - d0) / (d1 - d0)).collect();
    let [lo, mid, hi] = quantiles(&y, &h);
    let top = 1.0 + extra;
    Grown { dye: how.silver * (d1 - d0) / (1.0 - base), shift: mid, width: (hi - lo) / 2.0 / width, fog: (fog + extra).max(0.0) / top, exhaustion: c * top }
}
