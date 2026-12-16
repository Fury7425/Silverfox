//! The per-image pipeline (4.2 to 4.8) with caches, so a slider only re-runs what it affects (8).

use crate::{
    bake::{self, Finish, Look, Material, Printer, STOP, Space},
    blur::gaussian,
    profile::{Library, Polarity, Profile},
    spectra::{MID, N, Spec, nm, planck},
    upsample,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Filters in front of the camera lens. Exposure is compensated, as a through-the-lens meter would.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Filter {
    None,
    Yellow8,
    DeepYellow15,
    Orange21,
    Red25,
    Green58,
    Cooling80A,
    Warming85B,
}

impl Filter {
    pub const ALL: [Filter; 8] = [
        Filter::None,
        Filter::Yellow8,
        Filter::DeepYellow15,
        Filter::Orange21,
        Filter::Red25,
        Filter::Green58,
        Filter::Cooling80A,
        Filter::Warming85B,
    ];

    /// Transmittance. The yellow and red edges are placed so that Tri-X 400 gets the filter factors Kodak publishes for it
    /// (F-4017: No. 8 = 2, No. 15 = 2.5, No. 25 = 8). No. 21 and 58 are estimates; 80A and 85B are ideal 3200 K / 5500 K converters.
    pub fn spectrum(self) -> Spec {
        let edge = |l: f64, at: f64, w: f64| 1.0 / (1.0 + (-(l - at) / w).exp());
        let long = |at: f64| std::array::from_fn(|i| 0.9 * edge(nm(i), at, 4.0));
        let convert = |from: f64, to: f64| -> Spec {
            let (a, b) = (planck(from), planck(to));
            let r: Spec = std::array::from_fn(|i| b[i] / a[i]);
            let top = r.iter().cloned().fold(0.0, f64::max);
            r.map(|v| v / top)
        };
        match self {
            Filter::None => [1.0; N],
            Filter::Yellow8 => long(487.0),
            Filter::DeepYellow15 => long(524.0),
            Filter::Orange21 => long(555.0),
            Filter::Red25 => long(601.0),
            Filter::Green58 => std::array::from_fn(|i| 0.6 * edge(nm(i), 490.0, 6.0) * (1.0 - edge(nm(i), 575.0, 6.0))),
            Filter::Cooling80A => convert(3200.0, 5500.0),
            Filter::Warming85B => convert(5500.0, 3200.0),
        }
    }
}

/// The light a grey card is printed neutral for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrintLight {
    Daylight,
    /// The light the film is made for, such as 3200 K.
    Film,
    /// The light the digital camera measured, like a lab correcting each frame.
    Camera,
}

/// All user settings. Every multiplier is 1 for the real film.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Params {
    pub film: String,
    pub development: usize,
    /// Approximate push (+) or pull (-) in stops, for films without measured curves.
    pub push: f64,
    pub ev: f64,
    /// Extra stops given to highlights the digital camera has flattened.
    pub recover: f64,
    /// Long side of the film frame.
    pub frame_mm: f64,
    pub filter: Filter,
    /// Neutralise the scene light before it reaches the film.
    pub neutral_light: bool,
    pub grain: f64,
    pub halation: f64,
    pub interaction: f64,
    /// None: the film's default. Slides ignore it.
    pub print: Option<String>,
    pub grade: usize,
    pub print_light: PrintLight,
    pub auto_print: bool,
    /// Stops; positive prints lighter.
    pub brightness: f64,
    /// CC units away from the neutral filter pack. Positive adds that colour to the picture.
    pub yellow: f64,
    pub magenta: f64,
    pub glare: f64,
    pub black: f64,
    pub seed: u32,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            film: String::new(),
            development: 0,
            push: 0.0,
            ev: 0.0,
            recover: 0.0,
            frame_mm: 36.0,
            filter: Filter::None,
            neutral_light: false,
            grain: 1.0,
            halation: 1.0,
            interaction: 1.0,
            print: None,
            grade: 0,
            print_light: PrintLight::Daylight,
            auto_print: true,
            brightness: 0.0,
            yellow: 0.0,
            magenta: 0.0,
            glare: 0.005,
            black: 0.0,
            seed: 1,
        }
    }
}

/// A piece of a photo to render: linear scene RGB and where it lies on the film.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub w: usize,
    pub h: usize,
    pub rgb: &'a [[f32; 3]],
    /// Size of one pixel on the film, for a 1 mm long side: multiply by `Params::frame_mm`.
    pub px_um_per_mm: f64,
    pub x0: usize,
    pub y0: usize,
    /// Scene value at which the digital camera clipped.
    pub clip: f32,
    /// Scene RGB of the light the camera measured.
    pub light: [f32; 3],
    /// Must differ between any two different views.
    pub id: u64,
}

/// Display-encoded picture.
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[f32; 3]>,
}

struct Baked {
    film: Material,
    table: Vec<[f32; 3]>,
    finish: Finish,
}

#[derive(Default)]
pub struct Renderer {
    baked: Option<(String, Baked)>,
    /// Layer exposures after scatter and halation.
    exposure: Option<(String, Vec<Vec<f32>>)>,
    /// Film dye amounts.
    dyes: Option<(String, Vec<Vec<f32>>)>,
}

impl Renderer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn render(&mut self, lib: &Library, view: View, p: &Params, space: Space) -> Result<Frame, String> {
        if view.w == 0 || view.h == 0 || view.rgb.len() != view.w * view.h {
            return Err("empty picture".into());
        }
        let film = lib.films.iter().find(|f| f.id == p.film).ok_or_else(|| format!("unknown film {:?}", p.film))?;
        let px = view.px_um_per_mm * p.frame_mm;

        let light = if p.print_light == PrintLight::Camera && !p.neutral_light { view.light } else { [1.0; 3] };
        let key = format!("{p:?}{space:?}{light:?}");
        if self.baked.as_ref().is_none_or(|(k, _)| *k != key) {
            self.baked = Some((key, bake(lib, film, p, light, space)?));
        }
        let b = &self.baked.as_ref().unwrap().1;

        let key = format!("{} {} {px} {:?} {} {} {} {:?}", view.id, film.id, p.filter, p.halation, p.recover, p.neutral_light, view.light);
        if self.exposure.as_ref().is_none_or(|(k, _)| *k != key) {
            (self.exposure, self.dyes) = (None, None);
            self.exposure = Some((key.clone(), expose(film, b, view, p, px)));
        }

        let key = format!("{key} {} {} {} {} {} {}", p.development, p.push, p.ev, p.grain, p.interaction, p.seed);
        if self.dyes.as_ref().is_none_or(|(k, _)| *k != key) {
            self.dyes = None;
            let e = &self.exposure.as_ref().unwrap().1;
            self.dyes = Some((key, develop(film, b, e, view, p, px)));
        }

        let a = &self.dyes.as_ref().unwrap().1;
        let n = b.film.n;
        let rgb = (0..view.w * view.h).into_par_iter().map(|i| b.finish.at(std::array::from_fn(|k| if k < n { a[k][i] } else { 0.0 }))).collect();
        Ok(Frame { w: view.w, h: view.h, rgb })
    }
}

/// The print material a film ends up on, or None for a slide.
pub fn print_for<'a>(lib: &'a Library, film: &Profile, p: &Params) -> Result<Option<&'a Profile>, String> {
    if film.polarity == Polarity::Reversal {
        return Ok(None);
    }
    let usable = lib.prints_for(film);
    let pick = |id: &Option<String>| id.as_ref().and_then(|id| usable.iter().find(|q| q.id == *id).copied());
    pick(&p.print)
        .or_else(|| pick(&film.default_print))
        .or_else(|| usable.first().copied())
        .map(Some)
        .ok_or_else(|| format!("no print material for {}", film.name))
}

fn bake(lib: &Library, film: &Profile, p: &Params, light: [f32; 3], space: Space) -> Result<Baked, String> {
    let m = Material::new(film, p.development.min(film.developments.len() - 1), p.push, p.interaction)?;
    let table = m.exposure_table(p.filter);
    let look = Look { glare: p.glare, black: p.black, space };
    let finish = match print_for(lib, film, p)? {
        None => Finish::slide(&m, look),
        Some(q) => {
            let paper = Material::new(q, p.grade.min(q.developments.len() - 1), 0.0, 0.0)?;
            // More yellow or magenta light filtering makes a negative print less yellow or magenta.
            let pr = Printer::new(&m, paper, -p.yellow, -p.magenta, p.glare);
            // The card is photographed without the camera filter, so the filter's effect stays in the picture.
            let plain = if p.filter == Filter::None { table.clone() } else { m.exposure_table(Filter::None) };
            let card = |ev: f64| {
                if p.print_light == PrintLight::Film { m.develop([m.h0 + STOP * ev; 3]) } else { m.grey_card(&plain, light, ev) }
            };
            let s = pr.balance(&m, card(0.0), card(if p.auto_print { p.ev - p.push } else { 0.0 }));
            Finish::print(&m, pr, s.map(|v| v - STOP * p.brightness), look)
        }
    };
    Ok(Baked { film: m, table, finish })
}

/// Light on each emulsion layer, spread by scatter and halation (4.2, 4.3).
fn expose(film: &Profile, b: &Baked, v: View, p: &Params, px: f64) -> Vec<Vec<f32>> {
    let boost = (2f32).powf(p.recover as f32) - 1.0;
    let light = if p.neutral_light { v.light } else { [1.0; 3] };
    let all: Vec<[f32; 3]> = v
        .rgb
        .par_iter()
        .map(|c| {
            let c: [f32; 3] = std::array::from_fn(|k| c[k].max(0.0) / light[k]);
            let t = ((c[0].max(c[1]).max(c[2]) / v.clip - 0.6) / 0.4).clamp(0.0, 1.0);
            let g = 1.0 + boost * (t * t * (3.0 - 2.0 * t)).powi(2);
            upsample::lookup(&b.table, c.map(|x| x * g))
        })
        .collect();
    let ring = film.base.map(|s| bake::halation_kernel(s.thickness_um, s.index));
    (0..b.film.n)
        .map(|i| {
            let l = &film.layers[i];
            let mut e: Vec<f32> = all.par_iter().map(|c| c[i]).collect();
            if let Some(s) = l.scatter.filter(|s| s.sigma_um / px >= 0.3 && s.amount > 0.0) {
                let mut k = e.clone();
                gaussian(&mut k, v.w, v.h, s.sigma_um / px);
                let a = s.amount as f32;
                e.par_iter_mut().zip(&k).for_each(|(e, k)| *e += a * (k - *e));
            }
            let q = l.halation * p.halation;
            if let Some(ring) = ring.filter(|_| q > 0.0) {
                // Dividing by 1 + q keeps uniform areas unchanged: the published curves already contain halation.
                let mut sum: Vec<f32> = e.clone();
                for (w, sigma) in ring.into_iter().filter(|(w, _)| *w > 1e-6) {
                    let mut k = e.clone();
                    gaussian(&mut k, v.w, v.h, sigma / px);
                    let f = (q * w) as f32;
                    sum.par_iter_mut().zip(&k).for_each(|(s, k)| *s += f * k);
                }
                let f = 1.0 / (1.0 + q as f32);
                sum.par_iter_mut().for_each(|s| *s *= f);
                e = sum;
            }
            e
        })
        .collect()
}

/// Development with layer interaction and grain (4.4, 4.5). Returns dye amounts.
fn develop(film: &Profile, b: &Baked, e: &[Vec<f32>], v: View, p: &Params, px: f64) -> Vec<Vec<f32>> {
    let m = &b.film;
    let off = (m.h0 + STOP * (p.ev - p.push) - MID.log10()) as f32;
    let log = |e: f32| e.max(1e-6).log10() + off;
    let couple = m.m.iter().flatten().any(|v| *v != 0.0);
    let inhibitor: Vec<Vec<f32>> = if couple {
        (0..m.n)
            .map(|j| {
                let mut d: Vec<f32> = e[j].par_iter().map(|e| m.p[j].at(log(*e))).collect();
                gaussian(&mut d, v.w, v.h, film.coupling.sigma_um / px);
                d
            })
            .collect()
    } else {
        Vec::new()
    };
    let cloud = film.grain.map_or(0.0, |g| g.cloud_um) / px;
    (0..m.n)
        .map(|i| {
            let grain = p.grain > 0.0 && film.grain.is_some();
            let noise = if grain {
                let mut z: Vec<f32> =
                    (0..v.w * v.h).into_par_iter().map(|k| normal((v.x0 + k % v.w) as u32, (v.y0 + k / v.w) as u32, i as u32, p.seed)).collect();
                gaussian(&mut z, v.w, v.h, cloud);
                z
            } else {
                Vec::new()
            };
            // ponytail: normal approximation of the crystal counts; below about 20 crystals per pixel (pitch under 2.5 um) draw real counts.
            let amp = (p.grain / px) as f32;
            let w: [f32; 3] = std::array::from_fn(|j| m.m[i][j] as f32);
            e[i].par_iter()
                .enumerate()
                .map(|(k, e)| {
                    let red = log(*e) - inhibitor.iter().zip(w).map(|(d, w)| w * d[k]).sum::<f32>();
                    let mut d = m.g[i].at(red);
                    if grain {
                        d += amp * m.grain[i].at(red).max(0.0).sqrt() * noise[k];
                    }
                    m.dye_amount(i, d)
                })
                .collect()
        })
        .collect()
}

/// Standard normal value fixed to a place on the film, so grain stands still when panning and exports repeat exactly.
fn normal(x: u32, y: u32, layer: u32, seed: u32) -> f32 {
    let mut z = ((x as u64) << 32 | y as u64) ^ ((layer as u64) << 20 | seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next = || {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut r = z;
        r = (r ^ (r >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        r = (r ^ (r >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        r ^ (r >> 31)
    };
    next();
    let r = next();
    let u = ((r >> 32) as f32 + 0.5) / 4_294_967_296.0;
    let v = (r as u32) as f32 / 4_294_967_296.0;
    (-2.0 * u.max(1e-10).ln()).sqrt() * (std::f32::consts::TAU * v).cos()
}
