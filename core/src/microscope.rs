//! A look at the film itself: every silver halide crystal in a tiny patch, the photons it caught, and the dye cloud it leaves.
//! The crystals are those of the film's profile. Where each lies within its coat is random. Same as filmprof/microscope.py.

use crate::{
    Photo,
    bake::{STOP, Space},
    crystals::{self, COATS, Emulsion, Latent, at_cell, mix, poisson, size},
    profile::Library,
    render::{Frame, Params, Renderer, bench},
};

/// Photons that make a crystal developable, and the mean number at which half the crystals of an emulsion are.
const THRESHOLD: f32 = 6.0;
pub(crate) const HALF: f64 = 0.816_821; // log10, see CENTRE in filmprof/crystals.py
/// Size variation within one emulsion.
pub(crate) const SPREAD: f64 = 0.30;
/// Heights above the base of the fast, middle and slow coat of the blue, green and red layers, um: order and gelatin amounts of
/// sample 101 in US 6,696,232, scaled to its measured 24.2 um.
pub(crate) const DEPTH: [[(f64, f64); 3]; 3] =
    [[(20.1, 21.9), (17.1, 20.1), (17.1, 20.1)], [(14.4, 16.2), (12.0, 14.4), (10.3, 12.0)], [(7.6, 9.5), (5.7, 7.6), (3.2, 5.7)]];
const LIGHT: [[f32; 3]; 3] = [[0.235, 0.431, 1.0], [0.235, 0.902, 0.471], [1.0, 0.235, 0.275]];

const SIDE: usize = 560;
const GAP: usize = 16;
/// Width of the patch in which crystals are shown one by one, um.
const PATCH: f64 = 30.0;

/// What the six pictures show, left to right, top to bottom.
pub const LEGEND: [&str; 6] = [
    "the photo, with the place looked at",
    "600 um of film: the print",
    "90 um of film: the print",
    "30 um: the top layer's crystals from above, filled = developed",
    "30 um: cut through the film, lens side up",
    "30 um: the dye clouds on the film",
];

pub struct Slide {
    pub frame: Frame,
    pub crystals: usize,
    pub developed: usize,
    /// Layer, crystal diameter in um, photons the middle crystal absorbed.
    pub photons: Vec<(usize, f64, f32)>,
}

struct Crystal {
    layer: usize,
    coat: usize,
    x: f64,
    y: f64,
    diameter: f64,
    height: f64,
    developed: bool,
}

/// `at`: place in the photo, 0 to 1 from its left and top edge.
pub fn look(lib: &Library, photo: &Photo, p: &Params, at: (f64, f64)) -> Result<Slide, String> {
    let px = photo.view().px_um_per_mm * p.frame_mm;
    // Enough film around the spot for halation to reach it.
    let half = ((3000.0 / px).ceil() as usize).max(2);
    let cut = |t: f64, n: usize| {
        let c = ((t.clamp(0.0, 1.0) * n as f64) as usize).min(n.saturating_sub(1));
        (c.saturating_sub(half), (c + half + 1).min(n), c)
    };
    let ((x0, x1, cx), (y0, y1, cy)) = (cut(at.0, photo.w), cut(at.1, photo.h));
    let part = photo.crop(x0, y0, x1 - x0, y1 - y0);
    let (film, b) = bench(lib, part.view(), p, Space::Srgb, true)?;
    let m = &b.baked.film;
    let clouds = b.baked.clouds.as_ref().ok_or("no light table")?;
    let latent = Latent { layers: &b.layers, w: part.w, h: part.h, px };
    let (ox, oy) = ((cx - x0) as f64 * px + px / 2.0, (cy - y0) as f64 * px + px / 2.0);

    let coarse = Emulsion::new(m, film, 1.0);
    let fine = Emulsion::tuned(m, film, 0.25, coarse.tuning());
    let gain = coarse.balance(clouds, m.h0 + STOP * p.ev);
    let print = |e: &Emulsion, wide: f64, cell: f64, step: usize| {
        let n = (wide / cell) as usize / step;
        let first = |o: f64| ((o - wide / 2.0) / cell).round() as i64;
        let rgb = crystals::picture(e, &latent, (clouds, gain), &b.baked.finish, (n, n), step, (first(ox), first(oy)), (0, 0), p.seed as u64, &|_| ());
        enlarge(&rgb, n)
    };
    let mut tiles = vec![preview(lib, photo, p, (cx, cy))?, print(&coarse, 600.0, 1.0, 2), print(&fine, 90.0, 0.25, 1)];

    // The crystals one by one.
    let mut dice = Dice(mix(p.seed as u64 ^ 0x5EED), 0);
    let (mut all, mut photons) = (Vec::new(), Vec::new());
    for layer in 0..m.n {
        let fog = m.chemistry[layer].0;
        for s in &m.emulsions[layer] {
            let mean = s.grains_per_um2.unwrap_or(0.0) * coarse.more[layer] * PATCH * PATCH;
            let coat = COATS.iter().position(|(above, _)| size(s) > *above).unwrap_or(2);
            let mut caught = Vec::new();
            for _ in 0..dice.count(mean) as usize {
                let (x, y) = (dice.even() * PATCH, dice.even() * PATCH);
                let ln = (1.0 + SPREAD * SPREAD).ln();
                let relative = (ln.sqrt() * dice.normal() - ln / 2.0).exp();
                let cell = |o: f64, v: f64| ((o - PATCH / 2.0 + v) / 0.25).floor() as i64;
                let h = latent.cells(layer, (cell(ox, x), cell(oy, y)), 1, 1, 0.25)[0] as f64;
                let light = 10f64.powf(h - s.center + HALF) * relative * relative / (1.0 + SPREAD * SPREAD);
                let got = dice.count(light.min(1e6));
                caught.push(got);
                let (low, high) = if m.n == 3 { DEPTH[layer][coat] } else { (0.0, 8.0) };
                let height = low + (high - low) * dice.even();
                let developed = got >= THRESHOLD || dice.even() < fog;
                all.push(Crystal { layer, coat, x, y, diameter: size(s) * relative, height, developed });
            }
            caught.sort_by(f32::total_cmp);
            photons.push((layer, size(s), caught.get(caught.len() / 2).copied().unwrap_or(0.0)));
        }
    }
    let thick = film.sources.get("crystals").is_some_and(|s| s.contains("thick crystals"));
    tiles.push(from_above(&all, m.n));
    tiles.push(cut_through(&all, m.n, thick));

    let n = (PATCH / 0.25) as usize;
    let first = |o: f64| ((o - PATCH / 2.0) / 0.25).round() as i64;
    let margin = 28;
    let w = n + 2 * margin;
    let corner = (first(ox) - margin as i64, first(oy) - margin as i64);
    let dyes: Vec<Vec<f32>> = (0..m.n).map(|i| fine.dye(i, &latent.cells(i, corner, w, w, 0.25), w, corner, p.seed as u64)).collect();
    let film_light: Vec<[f32; 3]> = (0..n * n)
        .map(|k| {
            let c = (k / n + margin) * w + k % n + margin;
            m.on_light_table(std::array::from_fn(|i| dyes.get(i).map_or(0.0, |d| d[c] as f64)), Space::Srgb)
        })
        .collect();
    tiles.push(enlarge(&film_light, n));

    let (w, h) = (3 * SIDE + 4 * GAP, 2 * SIDE + 3 * GAP);
    let mut rgb = vec![[0.961f32, 0.961, 0.969]; w * h];
    for (k, tile) in tiles.iter().enumerate() {
        let (x, y) = (GAP + k % 3 * (SIDE + GAP), GAP + k / 3 * (SIDE + GAP));
        for (r, row) in tile.chunks(SIDE).enumerate() {
            rgb[(y + r) * w + x..][..SIDE].copy_from_slice(row);
        }
    }
    let developed = all.iter().filter(|c| c.developed).count();
    Ok(Slide { frame: Frame { w, h, rgb }, crystals: all.len(), developed, photons })
}

/// The whole photo on this film, fitted into a tile, with a square around the place looked at.
fn preview(lib: &Library, photo: &Photo, p: &Params, at: (usize, usize)) -> Result<Vec<[f32; 3]>, String> {
    let small = photo.resized(SIDE);
    let f = Renderer::new().render(lib, small.view(), p, Space::Srgb)?;
    let mut tile = vec![[0.961f32, 0.961, 0.969]; SIDE * SIDE];
    let (dx, dy) = ((SIDE - f.w.min(SIDE)) / 2, (SIDE - f.h.min(SIDE)) / 2);
    for y in 0..f.h.min(SIDE) {
        let wide = f.w.min(SIDE);
        tile[(y + dy) * SIDE + dx..][..wide].copy_from_slice(&f.rgb[y * f.w..][..wide]);
    }
    let (cx, cy) = ((dx + at.0 * f.w / photo.w) as i64, (dy + at.1 * f.h / photo.h) as i64);
    for k in -6i64..=6 {
        for (x, y) in [(cx + k, cy - 6), (cx + k, cy + 6), (cx - 6, cy + k), (cx + 6, cy + k)] {
            if (0..SIDE as i64).contains(&x) && (0..SIDE as i64).contains(&y) {
                tile[y as usize * SIDE + x as usize] = [1.0; 3];
            }
        }
    }
    Ok(tile)
}

/// A square picture of `n` x `n` pixels brought to tile size, read between pixels.
fn enlarge(a: &[[f32; 3]], n: usize) -> Vec<[f32; 3]> {
    let to = |i: usize| {
        let t = ((i as f32 + 0.5) * n as f32 / SIDE as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        (t as usize, (t as usize + 1).min(n - 1), t.fract())
    };
    (0..SIDE * SIDE)
        .map(|k| {
            let ((x0, x1, u), (y0, y1, v)) = (to(k % SIDE), to(k / SIDE));
            std::array::from_fn(|c| {
                let top = a[y0 * n + x0][c] * (1.0 - u) + a[y0 * n + x1][c] * u;
                let low = a[y1 * n + x0][c] * (1.0 - u) + a[y1 * n + x1][c] * u;
                top * (1.0 - v) + low * v
            })
        })
        .collect()
}

const DARK: [f32; 3] = [0.04, 0.04, 0.047];

fn colour(c: &Crystal, layers: usize) -> [f32; 3] {
    let full = if layers == 3 { LIGHT[c.layer] } else { [0.92; 3] };
    if c.developed { full } else { full.map(|v| v / 4.0) }
}

/// Draws at twice the size and averages, for smooth edges. `paint` gets a point in um and says which colour lies there.
struct Canvas {
    rgb: Vec<[f32; 3]>,
}

impl Canvas {
    const W: usize = SIDE * 2;
    const ZOOM: f64 = Self::W as f64 / PATCH;

    fn new() -> Canvas {
        Canvas { rgb: vec![DARK; Self::W * Self::W] }
    }

    /// Paint the points of a box around (x, y) for which `inside` holds; it gets distances from the centre. All in um.
    fn shape(&mut self, x: f64, y: f64, rx: f64, ry: f64, c: [f32; 3], inside: impl Fn(f64, f64) -> bool) {
        let span = |m: f64, r: f64| {
            let edge = |v: f64| (v * Self::ZOOM).clamp(0.0, Self::W as f64) as usize;
            edge(m - r)..(edge(m + r) + 1).min(Self::W)
        };
        for v in span(y, ry) {
            for u in span(x, rx) {
                if inside((u as f64 + 0.5) / Self::ZOOM - x, (v as f64 + 0.5) / Self::ZOOM - y) {
                    self.rgb[v * Self::W + u] = c;
                }
            }
        }
    }

    fn tile(&self) -> Vec<[f32; 3]> {
        (0..SIDE * SIDE)
            .map(|k| {
                let (x, y) = (k % SIDE * 2, k / SIDE * 2);
                let at = |i: usize| self.rgb[(y + i / 2) * Self::W + x + i % 2];
                std::array::from_fn(|c| (0..4).map(|i| at(i)[c]).sum::<f32>() / 4.0)
            })
            .collect()
    }
}

/// The crystals of the top layer. Flat silver bromide crystals are hexagons.
fn from_above(all: &[Crystal], layers: usize) -> Vec<[f32; 3]> {
    let mut canvas = Canvas::new();
    let mut top: Vec<&Crystal> = all.iter().filter(|c| c.layer == 0).collect();
    top.sort_by_key(|c| c.developed);
    for c in top {
        let r = c.diameter / 2.0;
        // Distance from the centre in units of the hexagon's own size, turned by an angle of its own.
        let turn = c.x * 7.0;
        let reach = |x: f64, y: f64| {
            (0..3).map(|k| (turn + k as f64 * std::f64::consts::FRAC_PI_3).sin_cos()).map(|(s, c)| (x * c + y * s).abs()).fold(0.0, f64::max) / (r * 0.866)
        };
        let line = 1.0 - (1.5 / Canvas::ZOOM / r).min(0.9);
        let filled = c.developed;
        canvas.shape(c.x, c.y, r, r, colour(c, layers), |x, y| {
            let d = reach(x, y);
            d <= 1.0 && (filled || d > line)
        });
    }
    canvas.tile()
}

/// A 1.5 um thin cut, lens side up.
fn cut_through(all: &[Crystal], layers: usize, thick: bool) -> Vec<[f32; 3]> {
    let mut canvas = Canvas::new();
    let mut cut: Vec<&Crystal> = all.iter().filter(|c| c.y < 1.5).collect();
    cut.sort_by_key(|c| (c.developed, c.coat));
    for c in cut {
        let half = if thick { c.diameter / 2.0 } else { (thickness(c.diameter) / 2.0).max(1.0 / Canvas::ZOOM) };
        canvas.shape(c.x, PATCH * 0.875 - c.height, c.diameter / 2.0, half, colour(c, layers), |x, y| x.abs() <= c.diameter / 2.0 && y.abs() <= half);
    }
    canvas.tile()
}

/// Flat crystals' thickness for a diameter, um: US 6,696,232, tables I to V.
pub(crate) fn thickness(d: f64) -> f64 {
    const T: [(f64, f64); 5] = [(0.05, 0.04), (0.55, 0.08), (0.66, 0.12), (1.2, 0.125), (2.6, 0.13)];
    let k = T.iter().position(|(x, _)| d < *x).unwrap_or(T.len());
    if k == 0 {
        return T[0].1;
    }
    if k == T.len() {
        return T[k - 1].1;
    }
    let ((x0, y0), (x1, y1)) = (T[k - 1], T[k]);
    y0 + (y1 - y0) * (d - x0) / (x1 - x0)
}

/// A repeatable stream of random numbers.
struct Dice(u64, i64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.1 += 1;
        at_cell(self.0, self.1, 0)
    }

    /// Evenly between 0 and 1.
    fn even(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        (-2.0 * self.even().max(1e-300).ln()).sqrt() * (std::f64::consts::TAU * self.even()).cos()
    }

    /// From a Poisson distribution.
    fn count(&mut self, mean: f64) -> f32 {
        poisson(mean as f32, self.next())
    }
}
