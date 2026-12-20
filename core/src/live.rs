//! The film at any minute of its development and at any magnification, from the whole photo down to single crystals.
//! The same model as filmprof/live.py.
//!
//! Crystals are not stored. Each size class has its own grid of cells on the film, and whole-number hashing gives every cell its crystals, so
//! the same place always shows the same ones, and a changed setting moves each crystal smoothly instead of rolling new dice. A crystal starts
//! at a random minute, sooner the more photons it caught, and then turns to silver, ever slower. Oxidised developer spreads from it and makes
//! dye; where clouds overlap, each makes less than it would alone. The mean dye follows the normal engine at every minute. What is too small
//! to see is drawn as an average: black silver and pale, undeveloped salt. Crystals fade in by size while zooming in.

use crate::{
    Photo,
    bake::{Curve, Finish, Lut, Material, STOP, Space, cdf},
    blur::gaussian,
    chemistry::{KNEE, Lab, remembered},
    crystals::{COATS, coats, size},
    microscope::{DEPTH, HALF, SPREAD, thickness},
    profile::{Bath, Library, Profile},
    render::{Frame, Params, bench},
    spectra::{MID, V3},
};
use rayon::prelude::*;
use std::{
    f64::consts::{LN_2, LN_10, PI, TAU},
    ops::Deref,
    sync::OnceLock,
};

/// Minutes in the colour developer of process E-6, which follows the first developer.
pub(crate) const SLIDE_SECOND: f64 = 6.0;
/// Development is worked out at this many even times.
pub(crate) const STEPS: usize = 10;
/// Crystals per cell: mean, and most. The limit leaves out under 0.3 %.
const PER_CELL: f64 = 6.0;
const SLOTS: i32 = 12;
/// Mean area of a hexagonal crystal over its mean diameter squared; sizes vary by 30 %.
const HEX: f64 = 0.649_519 * 1.09;
/// Share of the light a black crystal takes in black-and-white film.
const OPAQUE: f32 = 0.9;

// The cut. Heights in um above the lower edge of the film base's shown part.
const BASE: f64 = 3.0;
/// Height in the middle of the picture.
const MIDDLE: f64 = 14.5;
/// Crystals this near the cutting plane are drawn.
const SLAB: f64 = 0.9;
/// A cut crosses each cloud once, while from above all lie on each other: factor that makes both equally readable.
const DEEPER: f64 = 2.2;

// Colours as shown on the screen.
const TINT: [[f32; 3]; 3] = [[0.36, 0.5, 1.0], [0.3, 0.8, 0.45], [1.0, 0.36, 0.36]];
const GREY: [f32; 3] = [0.9, 0.9, 0.92];
const SALT: [f32; 3] = [0.97, 0.95, 0.9];
const SILVER: [f32; 3] = [0.065, 0.065, 0.075];
const SPECK: [f32; 3] = [1.0, 0.98, 0.86];
/// Crystals too small to see, undeveloped and black.
const CREAM: [f32; 3] = [0.96, 0.94, 0.89];
const SOOT: [f32; 3] = [0.08; 3];

#[derive(Debug, Clone)]
pub struct Stage {
    pub name: String,
    /// Minutes.
    pub from: f64,
    pub to: f64,
}

/// One silver halide crystal. Lengths in um; `x`, `y` from the frame's top left corner, `height` above the film base.
#[derive(Debug, Clone, Copy)]
pub struct Crystal {
    /// Blue-, green-, red-sensitive, or the only one.
    pub layer: usize,
    pub x: f64,
    pub y: f64,
    pub height: f64,
    pub diameter: f64,
    pub thickness: f64,
    pub photons: f64,
    /// Minute at which it starts to develop in the first bath, if it does.
    pub start: Option<f64>,
    /// Layer * 32 + emulsion, as the hash takes it.
    pub id: u32,
    class: usize,
    /// Share of a full circle.
    turn: f64,
    /// Start in normal development times; infinite: never.
    clock: f64,
}

/// One place on the film at one minute, per layer.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    /// Dye, or silver density.
    pub density: [f32; 3],
    /// Silver made so far in the first bath, before it becomes dye in a slide.
    pub development: [f32; 3],
    /// Area of silver per area of film.
    pub silver: [f32; 3],
    /// Stops by which the other layers hold each layer back.
    pub held_back: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Show {
    /// The film on a light table.
    Film,
    /// Cut through the film at the middle of the view, lens side up. For views up to 200 um wide.
    Cut,
    /// The positive: `tune` from a scan that still carries the orange mask (0) to balanced colours (1), and `grown`, the share of the paper's
    /// dye that is there. An illustration, the paper's development is not simulated.
    Positive { tune: f32, grown: f32 },
}

/// One picture of the film.
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    pub show: Show,
    /// Since the film went into the first developer.
    pub minute: f64,
    /// Middle of the view from the frame's top left corner, and its width, um. None: the whole frame.
    pub view: Option<(f64, f64, f64)>,
    pub size: (usize, usize),
    /// Screen points per pixel of the picture, which is below 1 on dense screens.
    pub point: f64,
    /// Only this layer. Applies close up, where layers can be told apart.
    pub layer: Option<usize>,
    /// Around the film, 0 to 1.
    pub background: [f32; 3],
    /// The steps that are not on the developer's clock, from 0 (not begun) to 1 (done): exposure, bleach and fixer. Film whose picture is
    /// silver is never bleached.
    pub exposed: f32,
    pub bleached: f32,
    pub fixed: f32,
}

impl Default for Shot {
    fn default() -> Shot {
        Shot {
            show: Show::Film,
            minute: 0.0,
            view: None,
            size: (960, 640),
            point: 1.0,
            layer: None,
            background: [0.125, 0.133, 0.149],
            exposed: 1.0,
            bleached: 0.0,
            fixed: 0.0,
        }
    }
}

/// Crystals of one size in one layer.
pub(crate) struct Class {
    pub(crate) id: u32,
    pub(crate) layer: usize,
    pub(crate) coat: usize,
    /// Place among the layer's emulsions.
    pub(crate) emulsion: usize,
    /// Per um^2, and width of a cell that holds `PER_CELL` of them.
    pub(crate) number: f64,
    pub(crate) cell: f64,
    pub(crate) diameter: f64,
    /// Log exposure that develops half of them normally.
    pub(crate) center: f64,
    /// Factor on the light by which this development lets more in.
    pub(crate) reach: f64,
    /// Share of its coat's coupler that one crystal per um^2 asks for.
    pub(crate) part: f64,
    pub(crate) fog: f64,
    pub(crate) depth: (f64, f64),
}

impl Class {
    /// Mean area of one crystal, um^2.
    pub(crate) fn area(&self) -> f64 {
        HEX * self.diameter * self.diameter
    }
}

pub(crate) struct Coat {
    pub(crate) layer: usize,
    pub(crate) coat: usize,
    /// Dye when every crystal has developed.
    pub(crate) full: f64,
    pub(crate) exhaustion: f64,
    pub(crate) cloud_um: f64,
}

/// Development, grain (variance times area) and area of silver, per layer.
type Grown = ([f32; 3], [f32; 3], [f32; 3]);

/// The film after some share of its development.
pub(crate) struct Step {
    pub(crate) film: Material,
    pub(crate) m: [[f32; 3]; 3],
    /// How much less light (log) the film got than the finished curve's own axis says.
    pub(crate) less: f32,
    /// Factors that lead to a published curve, if one was chosen.
    pub(crate) level: Vec<Curve>,
    pub(crate) silver: Vec<Curve>,
}

/// Log light on the layers, on a grid of cells of film.
struct Grid {
    w: usize,
    h: usize,
    cell: f64,
    light: Vec<[f32; 3]>,
    /// What the inhibitor that wanders in from around changes in the local sum, when the film is finished.
    drift: Vec<[f32; 3]>,
}

/// The development of a film from start to finish, without a photo.
pub struct Course {
    pub stages: Vec<Stage>,
    /// The film was developed as on a published curve that comes without a time, so the minutes are worked out.
    pub about: bool,
    pub(crate) n: usize,
    pub(crate) slide: bool,
    /// Makes dye, so the silver is only a step on the way.
    pub(crate) dyed: bool,
    thick: bool,
    pub(crate) bath: Bath,
    pub(crate) minutes: f64,
    /// Normal development times at the end of the first bath, and per minute.
    pub(crate) end: f64,
    pub(crate) pace: f64,
    /// How much less light (log) the film got than the finished curve's own axis says.
    pub(crate) less: f64,
    /// From 1/10 of the time to the finished film.
    pub(crate) steps: Vec<Step>,
    pub(crate) classes: Vec<Class>,
    pub(crate) coats: Vec<Coat>,
    /// Area of all crystals, and mean area of one, per layer.
    pub(crate) area: V3,
    pub(crate) clump: V3,
}

pub struct Live {
    /// Width and height.
    pub frame_um: (f64, f64),
    course: Course,
    seed: u32,
    grain: f64,
    /// The photo, then ever coarser by two.
    grids: Vec<Grid>,
    table: Lut,
    finish: Finish,
    lamp: f32,
}

impl Deref for Live {
    type Target = Course;

    fn deref(&self) -> &Course {
        &self.course
    }
}

impl Course {
    /// `m`: the film as the photo is made with it.
    pub(crate) fn new(film: &Profile, p: &Params, m: &Material) -> Result<Course, String> {
        let bath = film.baths.get(p.lab.bath).ok_or_else(|| format!("{} has no developer number {}", film.name, p.lab.bath))?.clone();
        let published = if p.development > 0 && p.lab.by_the_book() { Some(equal_minutes(film, p)?) } else { None };
        let (minutes, less) = published.unwrap_or((p.lab.minutes.unwrap_or(bath.minutes), 0.0));
        let at = |t: f64| Lab { minutes: Some(t.max(0.1)), ..p.lab };
        let (end, _) = at(minutes).clock(&bath)?;
        let pace = (end - at(0.9 * minutes).clock(&bath)?.0) / (0.1 * minutes);

        let last = Material::developed(film, &at(minutes), p.interaction)?;
        let (classes, coats) = emulsion(film, m, &last, p.seed);
        let step = |k: usize| -> Result<Step, String> {
            let lab = at(minutes * k as f64 / STEPS as f64);
            let now = Material::developed(film, &lab, p.interaction)?;
            let (u, hot) = lab.clock(&bath)?;
            let given = remembered(&bath, u, hot).0;
            let finished = k == STEPS;
            // The finished film is drawn on its own axis, so its silver is looked up with the light it really got.
            let (h0, off) = if finished { (m.h0, less) } else { (now.h0, 0.0) };
            let silver: Vec<Curve> = (0..m.n)
                .map(|i| {
                    let mine: Vec<(f64, f64, f64)> = classes
                        .iter()
                        .filter(|c| c.layer == i)
                        .map(|c| {
                            let s = &now.emulsions[i][c.emulsion];
                            (s.center, s.width, c.number * c.area() * given)
                        })
                        .collect();
                    Curve::of(h0, |h| mine.iter().map(|(center, width, area)| area * cdf((h - off - center) / width)).sum())
                })
                .collect();
            let mut level = Vec::new();
            if published.is_some() && !finished {
                for i in 0..m.n {
                    level.push(Curve::of(h0, |h| (m.p[i].at((h + less) as f32) / last.p[i].at(h as f32).max(1e-4)).clamp(0.4, 2.5) as f64));
                }
            }
            let film = if finished { m.clone() } else { now };
            let matrix = film.m.map(|r| r.map(|v| v as f32));
            Ok(Step { film, m: matrix, less: if finished { 0.0 } else { less as f32 }, level, silver })
        };
        let steps = (1..=STEPS).into_par_iter().map(step).collect::<Result<Vec<Step>, String>>()?;
        let area: V3 = std::array::from_fn(|i| classes.iter().filter(|c| c.layer == i).map(|c| c.number * c.area()).sum());
        let clump: V3 = std::array::from_fn(|i| {
            let squares: f64 = classes.iter().filter(|c| c.layer == i).map(|c| c.number * c.area() * c.area()).sum();
            squares / area[i].max(1e-9)
        });

        let mut stages = vec![Stage { name: bath.name.clone(), from: 0.0, to: minutes }];
        if m.reversal {
            stages.push(Stage { name: "colour developer".into(), from: minutes, to: minutes + SLIDE_SECOND });
        }
        Ok(Course {
            stages,
            about: published.is_some(),
            n: m.n,
            slide: m.reversal,
            dyed: m.n == 3 || film.process == "C-41",
            thick: film.sources.get("crystals").is_some_and(|s| s.contains("thick crystals")),
            bath,
            minutes,
            end,
            pace,
            less,
            steps,
            classes,
            coats,
            area,
            clump,
        })
    }

    /// Brightness of the lamp under the film. Set once per picture, so that it can be read: the finished film has a middle tone. `at`: light and
    /// drift at one point of the photo.
    pub(crate) fn lamp(&self, table: &Lut, w: usize, h: usize, at: &dyn Fn(usize) -> ([f32; 3], [f32; 3])) -> f32 {
        let spot = |i: usize, parts: usize, n: usize| ((i as f64 + 0.5) / parts as f64 * n as f64) as usize;
        let bright: f32 = (0..48)
            .map(|k| {
                let (light, drift) = at(spot(k / 8, 6, h) * w + spot(k % 8, 8, w));
                let c = table.at(self.dye(self.develop(light, drift, 1.0).0, 1.0)).map(|c| c.clamp(0.0, 1.0).powf(2.2));
                (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) / 48.0
            })
            .sum();
        (0.3 / bright.max(0.02)).clamp(1.0, 5.0)
    }

    /// Minutes until the film is done.
    pub fn minutes(&self) -> f64 {
        self.stages.last().map_or(self.minutes, |s| s.to)
    }

    /// Minutes a crystal needs to turn to silver completely. After `t` minutes of its own development, its silver is 1 - (1 - t / this)^2.
    pub fn life_minutes(&self) -> f64 {
        self.bath.life / self.pace.max(1e-9)
    }

    /// Shares of the first and second development that are done.
    fn shares(&self, minute: f64) -> (f64, f64) {
        let second = if self.slide { ((minute - self.minutes) / SLIDE_SECOND).clamp(0.0, 1.0) } else { 0.0 };
        ((minute / self.minutes).clamp(0.0, 1.0), second)
    }

    /// Normal development times after a share of the first development. Even, and at rest until the developer has soaked in.
    fn clock(&self, run: f64) -> f64 {
        (self.end - (1.0 - run) * self.minutes * self.pace).max(0.0)
    }

    /// From the arriving log light.
    pub(crate) fn develop(&self, x: [f32; 3], drift: [f32; 3], run: f64) -> Grown {
        let t = run * STEPS as f64;
        let k = (t as usize).min(STEPS - 1);
        let f = (t - k as f64) as f32;
        let at = |k: usize| -> Grown {
            if k == 0 { ([0.0; 3], [0.0; 3], [0.0; 3]) } else { self.steps[k - 1].develop(&x, drift.map(|d| d * k as f32 / STEPS as f32)) }
        };
        if f < 1e-5 {
            return at(k);
        }
        let b = at(k + 1);
        if f > 1.0 - 1e-5 {
            return b;
        }
        let a = at(k);
        (blend(a.0, b.0, f), blend(a.1, b.1, f), blend(a.2, b.2, f))
    }

    /// The finished film.
    pub(crate) fn done(&self) -> &Step {
        &self.steps[STEPS - 1]
    }

    /// Development to dye, or to silver density. What the first developer of a slide left over makes the dye in the second.
    pub(crate) fn dye(&self, dev: [f32; 3], second: f64) -> [f32; 3] {
        let film = &self.done().film;
        let far = grown(second) as f32;
        std::array::from_fn(|i| {
            if i >= self.n {
                0.0
            } else if self.slide {
                film.dye_amount(i, dev[i]) * far
            } else {
                dev[i].clamp(0.0, film.amax[i] as f32)
            }
        })
    }

    /// Share of a crystal that is silver. In slide film the second developer takes the crystals the first one left alone.
    fn silver(&self, c: &Crystal, run: f64, second: f64) -> f64 {
        if c.clock.is_finite() {
            grown((self.clock(run) - c.clock) / self.bath.life)
        } else if self.slide {
            grown(second)
        } else {
            0.0
        }
    }

    /// What a crystal gives to the dye, relative to the most possible at that time.
    fn share(&self, c: &Crystal, run: f64, second: f64) -> f64 {
        if self.slide {
            return if c.clock.is_infinite() && second > 0.0 { 1.0 } else { 0.0 };
        }
        self.silver(c, run, 0.0) / grown(self.clock(run) / self.bath.life).max(1e-9)
    }

    /// Whether a class belongs to this coat.
    fn within(&self, class: usize, o: &Coat) -> bool {
        (self.classes[class].layer, self.classes[class].coat) == (o.layer, o.coat)
    }
}

impl Live {
    /// The whole photo. Follows every setting of `p`.
    pub fn new(lib: &Library, photo: &Photo, p: &Params) -> Result<Live, String> {
        let film = lib.films.iter().find(|f| f.id == p.film).ok_or_else(|| format!("unknown film {:?}", p.film))?;
        if film.baths.is_empty() {
            return Err(format!("the development of {} is not simulated", film.name));
        }
        let (_, b) = bench(lib, photo.view(), p, Space::Srgb, false)?;
        let m = b.baked.film;
        let course = Course::new(film, p, &m)?;
        let px = photo.view().px_um_per_mm * p.frame_mm;
        let off = (m.h0 + STOP * p.ev - MID.log10()) as f32;
        let light: Vec<[f32; 3]> =
            (0..photo.w * photo.h).into_par_iter().map(|k| std::array::from_fn(|i| b.exposure.get(i).map_or(0.0, |e| e[k].max(1e-6).log10() + off))).collect();
        let done = course.done();
        let drift: Vec<[f32; 3]> =
            light.par_iter().enumerate().map(|(k, x)| std::array::from_fn(|i| b.layers.get(i).map_or(0.0, |l| l[k] - done.felt(x, i)))).collect();
        let table = m.light_table(Space::Srgb);
        let lamp = course.lamp(&table, photo.w, photo.h, &|k| (light[k], drift[k]));
        let mut grids = vec![Grid { w: photo.w, h: photo.h, cell: px, light, drift }];
        while grids.last().is_some_and(|g| g.w.min(g.h) > 256) {
            let next = grids[grids.len() - 1].halved();
            grids.push(next);
        }
        let frame_um = (photo.w as f64 * px, photo.h as f64 * px);
        Ok(Live { frame_um, course, seed: p.seed, grain: p.grain, grids, table, finish: b.baked.finish, lamp })
    }

    /// `x`, `y`: um from the frame's corner.
    pub fn at(&self, minute: f64, (x, y): (f64, f64)) -> Moment {
        let (run, second) = self.shares(minute);
        let (light, drift) = self.grids[0].at(x, y);
        let (development, _, silver) = self.develop(light, drift, run);
        let m = &self.done().m;
        let held_back = std::array::from_fn(|i| (0..3).map(|j| m[i][j] * development[j]).sum::<f32>() / STOP as f32);
        Moment { density: self.dye(development, second), development, silver, held_back }
    }

    /// Every crystal in a part of the film: left, top, right, bottom in um from the frame's corner.
    pub fn crystals(&self, area: (f64, f64, f64, f64)) -> Vec<Crystal> {
        (0..self.classes.len()).flat_map(|c| self.grow(c, area)).collect()
    }

    /// The crystals of one class, worked out from their place.
    fn grow(&self, class: usize, area: (f64, f64, f64, f64)) -> Vec<Crystal> {
        let c = &self.classes[class];
        let (x0, y0) = (area.0.max(0.0), area.1.max(0.0));
        let (x1, y1) = (area.2.min(self.frame_um.0), area.3.min(self.frame_um.1));
        if x0 >= x1 || y0 >= y1 {
            return Vec::new();
        }
        let cells = |a: f64, b: f64| (a / c.cell).floor() as i32..(b / c.cell).floor() as i32 + 1;
        let less = self.less;
        let spread = (1.0 + SPREAD * SPREAD).ln();
        let row = |j: i32| -> Vec<Crystal> {
            let mut out = Vec::new();
            for i in cells(x0, x1) {
                let u = random(i, j, c.id, -1)[0];
                let mut p = (-PER_CELL).exp();
                let (mut sum, mut n) = (p, 0);
                while u > sum && n < SLOTS {
                    n += 1;
                    p *= PER_CELL / n as f64;
                    sum += p;
                }
                for k in 0..n {
                    let r = random(i, j, c.id, 3 * k);
                    let (x, y) = ((i as f64 + r[0]) * c.cell, (j as f64 + r[1]) * c.cell);
                    if x < x0 || x > x1 || y < y0 || y > y1 {
                        continue;
                    }
                    let e = random(i, j, c.id, 3 * k + 1);
                    let relative = (spread.sqrt() * (-2.0 * (1.0 - e[0]).ln()).sqrt() * (TAU * e[1]).cos() - spread / 2.0).exp();
                    let (light, drift) = self.grids[0].at(x, y);
                    let h = (self.done().felt(&light, c.layer) + drift[c.layer]) as f64 - less;
                    let mean = (10f64.powf(h - c.center + HALF) * relative * relative / (1.0 + SPREAD * SPREAD)).min(1e6);
                    let photons = quantile(e[2], mean);
                    let mut clock = f64::INFINITY;
                    if e[2] > below_six(mean * c.reach) || e[3] < c.fog {
                        // When, given that it starts before the film leaves the bath.
                        let rate = self.bath.fog + (photons.max(0.5) / KNEE).powf(self.bath.order) * LN_2;
                        clock = -(random(i, j, c.id, 3 * k + 2)[0] * (-rate * self.end).exp_m1()).ln_1p() / rate;
                    }
                    let diameter = c.diameter * relative;
                    let plate = if self.thick { diameter } else { thickness(diameter) };
                    out.push(Crystal {
                        layer: c.layer,
                        x,
                        y,
                        // Not into the film base.
                        height: (c.depth.0 + r[2] * (c.depth.1 - c.depth.0)).max(plate / 2.0),
                        diameter,
                        thickness: plate,
                        photons,
                        start: clock.is_finite().then(|| (self.minutes - (self.end - clock) / self.pace.max(1e-9)).clamp(0.0, self.minutes)),
                        id: c.id,
                        class,
                        turn: r[3],
                        clock,
                    });
                }
            }
            out
        };
        cells(y0, y1).into_par_iter().flat_map_iter(row).collect()
    }

    /// Share of its dye a crystal loses because its neighbours used the same coupler.
    pub fn lost(&self, hit: &Crystal, minute: f64) -> f64 {
        let (run, second) = self.shares(minute);
        let Some(o) = self.coats.iter().find(|o| self.within(hit.class, o)) else { return 0.0 };
        let (r, wide) = (3.7 * o.cloud_um, 2.0 * o.cloud_um * o.cloud_um);
        let far = if self.slide { grown(second) } else { grown(self.clock(run) / self.bath.life) / grown(self.end / self.bath.life).max(1e-9) };
        let mut asked = 0.0;
        for k in (0..self.classes.len()).filter(|k| self.within(*k, o)) {
            for c in self.grow(k, (hit.x - r, hit.y - r, hit.x + r, hit.y + r)) {
                let d = (c.x - hit.x).powi(2) + (c.y - hit.y).powi(2);
                if d > 1e-9 {
                    asked += self.classes[k].part * self.share(&c, run, second) * (-d / wide).exp() / (PI * wide);
                }
            }
        }
        -(-o.exhaustion * far * asked).exp_m1()
    }

    pub fn picture(&self, s: &Shot) -> Frame {
        let (w, h) = (s.size.0.clamp(16, 8192), s.size.1.clamp(16, 8192));
        let tall = h as f64 / w as f64;
        let cut = s.show == Show::Cut;
        let (x, y, wide) = s.view.unwrap_or((self.frame_um.0 / 2.0, self.frame_um.1 / 2.0, self.frame_um.0.max(self.frame_um.1 / tall)));
        let wide = wide.clamp(4.0, if cut { 200.0 } else { 1e6 });
        let pitch = wide / w as f64;
        let v = View { y, left: x - wide / 2.0, top: y - wide * tall / 2.0, wide, tall: wide * tall, pitch, w, h };
        let (run, second) = self.shares(s.minute);

        // How far each class is drawn crystal by crystal, and which share of each layer's area that is.
        let positive = matches!(s.show, Show::Positive { .. });
        let dot = pitch / s.point.max(1e-3);
        let weight = |c: &Class| if positive { 0.0 } else { step(3.2, 7.0, (c.diameter / dot) as f32) };
        let seen: [f32; 3] = std::array::from_fn(|i| {
            let drawn: f64 = self.classes.iter().filter(|c| c.layer == i).map(|c| weight(c) as f64 * c.number * c.area()).sum();
            (drawn / self.area[i].max(1e-9)) as f32
        });
        // How far real clouds have replaced the statistical grain.
        let micro = if cut { 0.0 } else { step(0.0, 1.0, ((200.0 / wide).ln() / (200.0f64 / 75.0).ln()) as f32) };
        let alone = if s.layer.is_none() || self.n < 3 {
            0.0
        } else if cut {
            1.0
        } else {
            micro
        };
        let keep: [f32; 3] = std::array::from_fn(|i| if s.layer.is_none_or(|l| l == i) { 1.0 } else { 1.0 - alone });

        let cloudy = (micro > 0.0 || cut) && (run > 0.0 || second > 0.0);
        let far = 3.3 * self.coats.iter().map(|o| o.cloud_um).fold(0.3, f64::max);
        let area = (v.left - far, v.top - far, v.left + v.wide + far, v.top + v.tall + far);
        let needed = |k: &usize| cloudy || cut || weight(&self.classes[*k]) > 0.0;
        let found: Vec<(usize, Vec<Crystal>)> = (0..self.classes.len()).filter(needed).map(|k| (k, self.grow(k, area))).collect();
        let clouds = cloudy.then(|| self.clouds(&found, &v, far, run, second));

        let mut rgb = if cut {
            let level = clouds.as_ref().map_or([0.0; 3], |(_, level)| std::array::from_fn(|i| keep[i] * level[i]));
            self.cut(s, &v, &found, run, second, level)
        } else {
            let blank = Blank { seen, micro, keep, dyes: clouds.as_ref().map(|(dyes, _)| dyes) };
            self.film(s, &v, &blank, run, second)
        };
        if positive || (self.dyed && s.fixed >= 1.0) {
            return Frame { w, h, rgb };
        }

        let mut specks = Vec::new();
        for (k, list) in &found {
            let c = &self.classes[*k];
            let shown = if cut { weight(c).max(0.25) } else { weight(c) } * keep[c.layer] * keep[c.layer];
            if shown < 0.01 {
                continue;
            }
            for c in list.iter().filter(|c| !cut || (c.y - y).abs() <= SLAB) {
                specks.push(self.speck(c, s, &v, cut, shown, self.silver(c, run, second) as f32));
            }
        }
        let ink = Ink {
            cut,
            quiet: if !cut && self.n == 3 { 0.5 + 0.5 * alone } else { 1.0 },
            bleached: if self.dyed { s.bleached } else { 0.0 },
            fixed: s.fixed,
            dyed: self.dyed,
        };
        const BAND: usize = 32;
        rgb.par_chunks_mut(w * BAND).enumerate().for_each(|(b, rows)| specks.iter().for_each(|g| g.draw(rows, w, b * BAND, &ink)));
        Frame { w, h, rgb }
    }

    /// The film from above, or its positive, with everything that is not drawn crystal by crystal.
    fn film(&self, s: &Shot, v: &View, blank: &Blank, run: f64, second: f64) -> Vec<[f32; 3]> {
        let Blank { seen, micro, keep, dyes } = *blank;
        let n = self.n;
        let late = if self.slide { grown(second) as f32 } else { 1.0 };
        let sigma = self.coats.iter().map(|o| o.cloud_um).sum::<f64>() / self.coats.len().max(1) as f64;
        // Width of the film that one pixel averages over, its neighbours' shared clouds included.
        let across = (v.pitch * v.pitch + 4.0 * PI * sigma * sigma).sqrt();
        let grain = self.grain as f32;
        let (far, own) = ((across * across) as f32, (4.0 * PI * sigma * sigma) as f32);
        // Standard deviation of the density, over the square root of the grain's variance times area.
        let spread = late * (grain * grain * (1.0 - micro) / far + micro / own).max(0.0).sqrt();
        let curve = thin_table();
        let lamp = 1.0 + (self.lamp - 1.0) * (if self.slide { second } else { run }) as f32;
        let veil = if n == 3 { 0.17 } else { 0.34 };
        let bleached = if self.dyed { s.bleached } else { 0.0 };
        // Between the two levels of the photo closest to the size of a pixel.
        let fine = (v.pitch / self.grids[0].cell).log2().clamp(0.0, (self.grids.len() - 1) as f64);
        let (near, between) = (fine as usize, fine.fract() as f32);
        let mut rgb = vec![[0f32; 3]; v.w * v.h];
        rgb.par_chunks_mut(v.w).enumerate().for_each(|(r, row)| {
            let y = v.top + (r as f64 + 0.5) * v.pitch;
            for (k, o) in row.iter_mut().enumerate() {
                let x = v.left + (k as f64 + 0.5) * v.pitch;
                if x < 0.0 || y < 0.0 || x > self.frame_um.0 || y > self.frame_um.1 {
                    *o = s.background;
                    continue;
                }
                let (mut light, mut drift) = self.grids[near].at(x, y);
                if between > 0.0 {
                    let (a, b) = self.grids[near + 1].at(x, y);
                    (light, drift) = (blend(light, a, between), blend(drift, b, between));
                }
                let (dev, var, mut silver) = self.develop(light, drift, run);
                let even = self.dye(dev, second);
                let noise = if grain > 0.0 { self.noise(x, y, v.pitch / sigma, across, sigma) } else { [0.0; 3] };
                let raw = dyes.map_or(even, |d| d.at(x, y));
                let (mut dye, mut dev) = ([0f32; 3], [0f32; 3]);
                let calm = silver;
                for i in 0..n {
                    // Two unrelated patterns: share out their spread, not their values, or the grain would fade halfway.
                    let wide = var[i].max(0.0).sqrt();
                    dev[i] = grain * late * wide / across as f32 * noise[i] * (1.0 - micro).max(0.0).sqrt() + (raw[i] - even[i]) * micro.sqrt();
                    dye[i] = thin(curve, even[i], dev[i], spread * wide) * keep[i];
                    // Silver lies unevenly too, the more so the larger its crystals.
                    let clump = self.clump[i] as f32;
                    let uneven = (silver[i].max(0.0) * clump / ((v.pitch * v.pitch) as f32 + 4.0 * clump) / (1.0 - seen[i]).max(0.1)).sqrt();
                    silver[i] = (silver[i] + grain * uneven * noise[i]).max(0.0) * keep[i];
                }
                if let Show::Positive { tune, grown } = s.show {
                    // A print is made through a lens: it gets the grain as it lies, not corrected for single grains.
                    let seen = if self.slide { dye } else { std::array::from_fn(|i| (even[i] + dev[i]) * keep[i]) };
                    *o = self.finish.positive(seen, tune, grown);
                    continue;
                }
                let (mut black, mut pale) = ([0f32; 3], [0f32; 3]);
                for i in 0..n {
                    let left = (self.area[i] as f32 * keep[i] - silver[i]).max(0.0);
                    let (all, rest) = if self.slide { (silver[i] + left * late, left * (1.0 - late)) } else { (silver[i], left) };
                    black[i] = all * (1.0 - bleached);
                    pale[i] = (rest + all * bleached) * (1.0 - s.fixed);
                }
                if !self.dyed {
                    // The engine's density is the silver itself. Crystals that are drawn one by one leave it.
                    let taken = OPAQUE * std::f32::consts::LOG10_E * calm[0] * keep[0] * seen[0];
                    let left = (1.0 - seen[0]).max(0.0).sqrt();
                    dye[0] = thin(curve, (even[0] * keep[0] - taken).max(0.0), dev[0] * keep[0] * left, spread * var[0].max(0.0).sqrt() * left);
                }
                let lit = self.table.at(dye).map(|c| {
                    let c = c.clamp(0.0, 1.0).powf(2.2) * lamp;
                    (c / (1.0 + (c - 0.8).max(0.0))).powf(1.0 / 2.2)
                });
                // Crystals cover at random, so the average is over four kinds of spot: never blackened (the last), or last blackened in one of
                // the layers. Pale salt above lies over each.
                let (mut spots, mut part) = ([SOOT, SOOT, SOOT, lit], [0.0, 0.0, 0.0, 1.0f32]);
                for i in (0..n).rev() {
                    let clear = (-veil * pale[i] * (1.0 - seen[i])).exp();
                    let open = if self.dyed { (-black[i] * (1.0 - seen[i])).exp() } else { 1.0 };
                    for j in i + 1..4 {
                        part[i] += part[j] * (1.0 - open);
                        part[j] *= open;
                        spots[j] = blend(CREAM, spots[j], clear);
                    }
                    spots[i] = blend(CREAM, SOOT, clear.sqrt());
                }
                *o = std::array::from_fn(|c| (0..4).map(|j| part[j] * spots[j][c].max(0.0).powf(2.2)).sum::<f32>().clamp(0.0, 1.0).powf(1.0 / 2.2));
            }
        });
        rgb
    }

    /// Dye where the clouds of these crystals are, brought to the engine's average over the view, and the factors that did it.
    fn clouds(&self, found: &[(usize, Vec<Crystal>)], v: &View, far: f64, run: f64, second: f64) -> (Sheet, [f32; 3]) {
        let cell = self.coats.iter().map(|o| o.cloud_um).fold(f64::MAX, f64::min) / 2.3;
        let (w, h) = (((v.wide + 2.0 * far) / cell).ceil() as usize, ((v.tall + 2.0 * far) / cell).ceil() as usize);
        let (left, top) = (v.left - far, v.top - far);
        let maps: Vec<(usize, Vec<f32>)> = self
            .coats
            .par_iter()
            .map(|o| {
                let mut asked = vec![0f32; w * h];
                for (k, list) in found.iter().filter(|(k, _)| self.within(*k, o)) {
                    let each = self.classes[*k].part / (cell * cell);
                    for c in list {
                        let (i, j) = (((c.x - left) / cell) as usize, ((c.y - top) / cell) as usize);
                        if i < w && j < h {
                            asked[j * w + i] += (each * self.share(c, run, second)) as f32;
                        }
                    }
                }
                // Sorting crystals into cells has already spread them a little.
                gaussian(&mut asked, w, h, (o.cloud_um * o.cloud_um - cell * cell / 12.0).max(0.0).sqrt() / cell);
                o.use_up(&mut asked);
                (o.layer, asked)
            })
            .collect();
        let mut sheet = Sheet { rgb: vec![[0.0; 3]; w * h], w, h, left, top, cell };
        for (layer, map) in maps {
            sheet.rgb.iter_mut().zip(map).for_each(|(o, d)| o[layer] += d);
        }
        let (mut have, mut want) = ([0f64; 3], [0f64; 3]);
        for j in 0..h {
            let y = top + (j as f64 + 0.5) * cell;
            for i in 0..w {
                let x = left + (i as f64 + 0.5) * cell;
                if x < v.left || x > v.left + v.wide || y < v.top || y > v.top + v.tall {
                    continue;
                }
                let (light, drift) = self.grids[0].at(x, y);
                let dye = self.dye(self.develop(light, drift, run).0, second);
                for c in 0..self.n {
                    have[c] += sheet.rgb[j * w + i][c] as f64;
                    want[c] += dye[c] as f64;
                }
            }
        }
        let level: [f32; 3] = std::array::from_fn(|c| if want[c] > 0.0 { (want[c] / have[c].max(1e-9)).clamp(0.0, 30.0) as f32 } else { 0.0 });
        sheet.rgb.iter_mut().for_each(|o| *o = std::array::from_fn(|c| o[c] * level[c]));
        (sheet, level)
    }

    /// The film cut through at the middle of the view, without its crystals. `level`: factors on the dye of each layer.
    fn cut(&self, s: &Shot, v: &View, found: &[(usize, Vec<Crystal>)], run: f64, second: f64, level: [f32; 3]) -> Vec<[f32; 3]> {
        let w = (v.wide / 0.45).clamp(64.0, 200.0) as usize;
        let h = ((w * v.h) as f64 / v.w as f64).round().max(8.0) as usize;
        let cell = v.wide / w as f64;
        let top = MIDDLE + v.tall / 2.0;
        let mut dye = vec![[0f32; 3]; w * h];
        if self.dyed && level.iter().any(|l| *l > 0.0) {
            let maps: Vec<(usize, Vec<f32>)> = self
                .coats
                .par_iter()
                .map(|o| {
                    let (sigma, mut asked) = (o.cloud_um, vec![0f32; w * h]);
                    let near = |m: f64, n: usize| -> std::ops::Range<usize> {
                        let edge = |v: f64| (v / cell).clamp(0.0, n as f64) as usize;
                        edge(m - 3.5 * sigma)..(edge(m + 3.5 * sigma) + 1).min(n)
                    };
                    let bell = |d: f64| (-d * d / (2.0 * sigma * sigma)).exp() as f32;
                    for (k, list) in found.iter().filter(|(k, _)| self.within(*k, o)) {
                        let each = (self.classes[*k].part * DEEPER / (TAU * sigma * sigma)) as f32;
                        for c in list {
                            let most = each * self.share(c, run, second) as f32 * bell(c.y - v.y);
                            if most < 1e-5 {
                                continue;
                            }
                            let (x, y) = (c.x - v.left, top - BASE - c.height);
                            let columns = near(x, w);
                            let first = columns.start;
                            let across: Vec<f32> = columns.map(|i| bell((i as f64 + 0.5) * cell - x)).collect();
                            for j in near(y, h) {
                                let a = most * bell((j as f64 + 0.5) * cell - y);
                                asked[j * w + first..][..across.len()].iter_mut().zip(&across).for_each(|(o, b)| *o += a * b);
                            }
                        }
                    }
                    o.use_up(&mut asked);
                    (o.layer, asked)
                })
                .collect();
            for (layer, map) in maps {
                dye.iter_mut().zip(map).for_each(|(o, d)| o[layer] += d * level[layer]);
            }
        }
        let rgb: Vec<[f32; 3]> = dye.into_iter().map(|d| self.table.at(d).map(|c| c.clamp(0.0, 1.0))).collect();
        let sheet = Sheet { rgb, w, h, left: 0.0, top: 0.0, cell };
        let skin = BASE + if self.n == 3 { 23.0 } else { 9.0 };
        let edge = |at: f64, up: f64| step((at - v.pitch) as f32, (at + v.pitch) as f32, up as f32);
        let mut rgb = vec![[0f32; 3]; v.w * v.h];
        rgb.par_chunks_mut(v.w).enumerate().for_each(|(r, row)| {
            let y = (r as f64 + 0.5) * v.pitch;
            let up = top - y;
            let inside = edge(BASE, up) * (1.0 - edge(skin, up));
            for (k, o) in row.iter_mut().enumerate() {
                let c = sheet.at((k as f64 + 0.5) * v.pitch, y);
                let around = if up < BASE { blend(s.background, c, 0.45) } else { s.background };
                *o = blend(around, c, inside);
            }
        });
        rgb
    }

    /// Noise that stays where it is on the film, as coarse as the film that a pixel averages over (`across`, um): a mix of the two closest
    /// sizes, and close up soft clouds as large as the film's own. `clouds`: pixel over cloud width.
    // ponytail: one cloud size for all layers; the real clouds take over below 200 um
    fn noise(&self, x: f64, y: f64, clouds: f64, across: f64, sigma: f64) -> [f32; 3] {
        let tag = 4096u32.wrapping_mul(self.seed.wrapping_sub(1));
        let bell = |i: i32, j: i32, k: u32| -> [f32; 3] {
            let (a, b) = (random(i, j, k, 11), random(i, j, k, 12));
            let f = |u: f64, v: f64| ((-2.0 * (1.0 - u).ln()).sqrt() * (TAU * v).cos()) as f32;
            [f(a[0], a[1]), f(a[2], a[3]), f(b[0], b[1])]
        };
        let mut out = [0f32; 3];
        let soft = step(3.3, 1.8, clouds as f32);
        if soft < 1.0 {
            let l = (across / 1.6).log2();
            let k = l.floor();
            let turn = (l - k) * PI / 2.0;
            for (k, share) in [(k as i32, turn.cos()), (k as i32 + 1, turn.sin())] {
                let cell = 1.6 * 2f64.powi(k);
                let b = bell((x / cell).floor() as i32, (y / cell).floor() as i32, tag.wrapping_add((1000 + k) as u32));
                let share = share as f32 * (1.0 - soft).sqrt();
                (0..3).for_each(|c| out[c] += b[c] * share);
            }
        }
        if soft > 0.0 {
            let r = 3.02 * sigma;
            let (i, j) = ((x / r).floor() as i32, (y / r).floor() as i32);
            for q in -1..=1 {
                for p in -1..=1 {
                    let at = random(i + p, j + q, tag.wrapping_add(999), 13);
                    let d = ((i + p) as f64 + at[0] - x / r).powi(2) + ((j + q) as f64 + at[1] - y / r).powi(2);
                    if d < 1.0 {
                        let share = (1.0 - d).powi(3) as f32 * 1.49 * soft.sqrt();
                        let b = bell(i + p, j + q, tag.wrapping_add(999));
                        (0..3).for_each(|c| out[c] += b[c] * share);
                    }
                }
            }
        }
        out
    }

    fn speck(&self, c: &Crystal, s: &Shot, v: &View, cut: bool, weight: f32, silver: f32) -> Speck {
        let r = (c.diameter / 2.0 / v.pitch) as f32;
        let turn = (TAU * c.turn) as f32;
        let (sin, cos) = turn.sin_cos();
        let y = if cut { MIDDLE + v.tall / 2.0 - BASE - c.height } else { c.y - v.top };
        Speck {
            x: ((c.x - v.left) / v.pitch) as f32,
            y: (y / v.pitch) as f32,
            rx: r,
            ry: if cut { ((c.thickness / 2.0 / v.pitch) as f32).max(1.1) } else { r },
            turn: if cut { (0.0, 1.0) } else { (sin, cos) },
            // Where the silver starts to grow: the speck the light left, halfway out.
            from: ((3.0 * turn).cos() * 0.5, if cut { 0.0 } else { (3.0 * turn).sin() * 0.5 }),
            weight,
            silver,
            latent: step(2.0, 9.0, c.photons as f32 * s.exposed),
            tint: if self.n == 3 { TINT[c.layer] } else { GREY },
        }
    }
}

impl Step {
    /// Log exposure at which layer `i` effectively develops, from the arriving light.
    fn felt(&self, x: &[f32; 3], i: usize) -> f32 {
        if i >= self.film.n {
            return 0.0;
        }
        let held: f32 = (0..self.film.n).map(|j| self.m[i][j] * self.film.p[j].at(x[j] - self.less)).sum();
        self.film.eff[i].at(x[i] - self.less - held)
    }

    fn develop(&self, x: &[f32; 3], drift: [f32; 3]) -> Grown {
        let (mut dev, mut var, mut silver) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        for i in 0..self.film.n {
            let e = self.felt(x, i) + drift[i];
            dev[i] = self.film.p[i].at(e) * self.level.get(i).map_or(1.0, |l| l.at(e));
            var[i] = self.film.grain[i].at(e);
            silver[i] = self.silver[i].at(e);
        }
        (dev, var, silver)
    }
}

impl Grid {
    /// Light and drift at a place, um.
    fn at(&self, x: f64, y: f64) -> ([f32; 3], [f32; 3]) {
        let to = |v: f64, n: usize| {
            let t = (v / self.cell - 0.5).clamp(0.0, (n - 1) as f64);
            (t as usize, (t as usize + 1).min(n - 1), t.fract() as f32)
        };
        let ((x0, x1, u), (y0, y1, v)) = (to(x, self.w), to(y, self.h));
        let read = |a: &[[f32; 3]]| blend(blend(a[y0 * self.w + x0], a[y0 * self.w + x1], u), blend(a[y1 * self.w + x0], a[y1 * self.w + x1], u), v);
        (read(&self.light), read(&self.drift))
    }

    /// Twice as coarse. The last row or column of an odd size is counted twice.
    fn halved(&self) -> Grid {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let mean = |a: &[[f32; 3]]| -> Vec<[f32; 3]> {
            (0..w * h)
                .into_par_iter()
                .map(|k| {
                    let (x, y) = (2 * (k % w), 2 * (k / w));
                    let (x1, y1) = ((x + 1).min(self.w - 1), (y + 1).min(self.h - 1));
                    let of = |x: usize, y: usize| a[y * self.w + x];
                    std::array::from_fn(|c| (of(x, y)[c] + of(x1, y)[c] + of(x, y1)[c] + of(x1, y1)[c]) / 4.0)
                })
                .collect()
        };
        Grid { w, h, cell: 2.0 * self.cell, light: mean(&self.light), drift: mean(&self.drift) }
    }
}

impl Coat {
    /// Demand for coupler to dye: where clouds overlap they compete for it.
    fn use_up(&self, asked: &mut [f32]) {
        let c = self.exhaustion as f32;
        let scale = self.full as f32 / -(-c).exp_m1();
        asked.iter_mut().for_each(|x| *x = scale * -(-c * *x).exp_m1());
    }
}

/// The crystals of a film. `finished`: the material the photo is made with, `last`: the simulated development that comes closest to it.
fn emulsion(film: &Profile, finished: &Material, last: &Material, seed: u32) -> (Vec<Class>, Vec<Coat>) {
    let (mut classes, mut all) = (Vec::new(), Vec::new());
    let n = finished.n;
    let place = |d: f64| if n == 3 { COATS.iter().position(|(above, _)| d > *above).unwrap_or(2) } else { 0 };
    for layer in 0..n {
        let (new, old) = (&last.emulsions[layer], &film.developments[0].layers[layer].sublayers);
        let count = film.grain.as_ref().and_then(|g| g.count.get(layer)).copied().unwrap_or(1.0);
        let used: Vec<usize> = (0..old.len()).filter(|j| old[*j].amount > 0.0 && old[*j].grains_per_um2.is_some_and(|v| v > 0.0)).collect();
        for j in used.iter().copied() {
            let (a, b) = (&new[j], &old[j]);
            let coat = place(size(b));
            let supply: f64 = used.iter().filter(|k| place(size(&old[**k])) == coat).map(|k| new[*k].amount).sum();
            let number = b.grains_per_um2.unwrap_or(1.0) * count;
            classes.push(Class {
                id: ((layer * 32 + j) as u32).wrapping_add(1024u32.wrapping_mul(seed.wrapping_sub(1))),
                layer,
                coat,
                emulsion: j,
                number,
                cell: (PER_CELL / number).sqrt(),
                diameter: size(b),
                center: b.center,
                reach: 10f64.powf(b.center - a.center),
                part: a.amount / supply / number,
                fog: last.chemistry[layer].0,
                depth: if n == 3 { DEPTH[layer][coat] } else { (0.3, 8.0) },
            });
        }
        let c = finished.chemistry[layer].1.max(1e-3);
        let fog = if finished.reversal { 0.0 } else { last.chemistry[layer].0 };
        let base = (-c * fog).exp_m1() / (-c).exp_m1();
        for (coat, dye, cloud_um) in coats(last, film, layer) {
            all.push(Coat { layer, coat, full: dye / (1.0 - base), exhaustion: c, cloud_um });
        }
    }
    // From the bottom up, large ones first: the order in which they are drawn.
    classes.sort_by(|a, b| (a.depth.0 + a.depth.1).total_cmp(&(b.depth.0 + b.depth.1)).then(b.diameter.total_cmp(&a.diameter)));
    (classes, all)
}

/// Minutes after which a grey card is as dense as on the chosen published curve, which comes without a time, and by how much less light (log)
/// the film got than the curve's own axis says. Where the profile gives the grey card's exposure, every curve is drawn with its own speed's grey
/// card there.
fn equal_minutes(film: &Profile, p: &Params) -> Result<(f64, f64), String> {
    let which = p.development.min(film.developments.len() - 1);
    let curve = Material::new(film, which, p.interaction)?;
    let less = match (film.h_mid, film.developments[which].ei, film.iso) {
        (Some(_), Some(ei), Some(iso)) => (ei / iso).log10(),
        _ => 0.0,
    };
    let dense = |m: &Material, h: f64| -> f64 { m.develop([h; 3])[..m.n].iter().sum::<f64>() * if m.reversal { -1.0 } else { 1.0 } };
    let aim = dense(&curve, curve.h0);
    let normal = film.baths.get(p.lab.bath).ok_or("no such developer")?.minutes;
    let (mut short, mut long) = (normal * 0.2, normal * 5.0);
    for _ in 0..24 {
        let middle = (short + long) / 2.0;
        let lab = Lab { minutes: Some(middle), ..p.lab };
        if dense(&Material::developed(film, &lab, p.interaction)?, curve.h0 - less) < aim { short = middle } else { long = middle }
    }
    Ok(((short + long) / 2.0, less))
}

/// Four random numbers for four whole numbers: PCG 4D (Jarzynski and Olano 2020). 32 bits, so a graphics card finds the same; the top 24 count.
pub fn hashed(x: i32, y: i32, z: u32, w: i32) -> [u32; 4] {
    let mut v = [x as u32, y as u32, z, w as u32].map(|v| v.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    let round = |v: &mut [u32; 4]| {
        v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[3]));
        v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
        v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]));
        v[3] = v[3].wrapping_add(v[1].wrapping_mul(v[2]));
    };
    round(&mut v);
    v = v.map(|v| v ^ (v >> 16));
    round(&mut v);
    v.map(|v| v >> 8)
}

fn random(x: i32, y: i32, z: u32, w: i32) -> [f64; 4] {
    hashed(x, y, z, w).map(|v| v as f64 / 16_777_216.0)
}

/// Photons at quantile `q` of a Poisson distribution. Above a mean of 25 a close formula.
fn quantile(q: f64, mean: f64) -> f64 {
    if mean > 25.0 {
        let q = q.clamp(1e-6, 0.999_999);
        return (mean + mean.sqrt() * (q.powf(0.135) - (1.0 - q).powf(0.135)) / 0.1975 + 0.5).floor().max(0.0);
    }
    let mut p = (-mean).exp();
    let mut sum = p;
    for n in 0..60 {
        if q <= sum {
            return n as f64;
        }
        p *= mean / (n + 1) as f64;
        sum += p;
    }
    60.0
}

/// Chance of fewer than six photons.
fn below_six(m: f64) -> f64 {
    if m > 60.0 { 0.0 } else { (-m).exp() * (1.0 + m * (1.0 + m / 2.0 * (1.0 + m / 3.0 * (1.0 + m / 4.0 * (1.0 + m / 5.0))))) }
}

/// Silver of a crystal after a share `t` of its life.
fn grown(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(2)
}

const THIN: (usize, usize) = (192, 64);

/// For a density of 0 to 4 (192 columns) whose grain has a spread of 0 to 4 (64 rows): how far to shift the middle of a bell curve, cut off at
/// zero, so that its average light is still 10^-density. Grain makes some spots thin and others dense, and a thin spot lets through more than
/// a dense one holds back; but grain must not change how much light a film lets through.
pub fn thin_table() -> &'static [f32] {
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        // Upper tail of the bell curve times exp(y^2 / 2), for y >= 0. Numerical Recipes' erfc.
        let mills = |y: f64| {
            let t = 1.0 / (1.0 + 0.5 * y / std::f64::consts::SQRT_2);
            const C: [f64; 10] = [0.17087277, -0.82215223, 1.48851587, -1.13520398, 0.27886807, -0.18628806, 0.09678418, 0.37409196, 1.00002368, -1.26551223];
            0.5 * t * C.iter().fold(0.0, |a, v| a * t + v).exp()
        };
        let mut out = vec![0f32; THIN.0 * THIN.1];
        for j in 1..THIN.1 {
            for i in 0..THIN.0 {
                let (d, s) = (4.0 * i as f64 / (THIN.0 - 1) as f64, 4.0 * j as f64 / (THIN.1 - 1) as f64);
                let (mut low, mut high) = (-3.0 * s, d + LN_10 * s * s / 2.0 + 1e-6);
                for _ in 0..26 {
                    let m = (low + high) / 2.0;
                    // Light through the spots that are cut off at zero, and through the others.
                    let y = LN_10 * s - m / s;
                    let others = if y > 0.0 { (-m * m / (2.0 * s * s)).exp() * mills(y) } else { (-LN_10 * m + (LN_10 * s).powi(2) / 2.0).exp() * cdf(-y) };
                    if cdf(-m / s) + others > 10f64.powf(-d) { low = m } else { high = m }
                }
                out[j * THIN.0 + i] = ((low + high) / 2.0 - d) as f32;
            }
        }
        out
    })
}

/// Density `d` with grain: `dev` from the mean here, `sd` its standard deviation.
fn thin(table: &[f32], d: f32, dev: f32, sd: f32) -> f32 {
    let to = |v: f32, n: usize| {
        let t = v.clamp(0.0, 4.0) / 4.0 * (n - 1) as f32;
        let k = (t as usize).min(n - 2);
        (k, t - k as f32)
    };
    let ((i, u), (j, v)) = (to(d, THIN.0), to(sd, THIN.1));
    let row = |j: usize| table[j * THIN.0 + i] + (table[j * THIN.0 + i + 1] - table[j * THIN.0 + i]) * u;
    (d + dev + row(j) + (row(j + 1) - row(j)) * v).max(0.0)
}

/// Goes from 0 at `a` to 1 at `b`, smoothly.
fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn blend(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

/// The part of the film in a picture, um.
struct View {
    /// Its middle, where a cut goes through.
    y: f64,
    left: f64,
    top: f64,
    wide: f64,
    tall: f64,
    /// Film per pixel.
    pitch: f64,
    w: usize,
    h: usize,
}

/// What the averages leave to single crystals and clouds.
#[derive(Clone, Copy)]
struct Blank<'a> {
    /// Share of each layer's crystals that is drawn one by one.
    seen: [f32; 3],
    /// How far real clouds replace the statistical grain, and those clouds.
    micro: f32,
    dyes: Option<&'a Sheet>,
    /// How much of each layer is shown.
    keep: [f32; 3],
}

/// Colours or dyes on a coarse grid, read between its cells.
struct Sheet {
    rgb: Vec<[f32; 3]>,
    w: usize,
    h: usize,
    left: f64,
    top: f64,
    /// Width of a cell, um.
    cell: f64,
}

impl Sheet {
    fn at(&self, x: f64, y: f64) -> [f32; 3] {
        let to = |v: f64, n: usize| {
            let t = (v / self.cell - 0.5).clamp(0.0, (n - 1) as f64);
            (t as usize, (t as usize + 1).min(n - 1), t.fract() as f32)
        };
        let ((x0, x1, u), (y0, y1, v)) = (to(x - self.left, self.w), to(y - self.top, self.h));
        let row = |y: usize| blend(self.rgb[y * self.w + x0], self.rgb[y * self.w + x1], u);
        blend(row(y0), row(y1), v)
    }
}

/// A crystal in the picture. Lengths in pixels.
struct Speck {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    /// Sine and cosine of its angle.
    turn: (f32, f32),
    from: (f32, f32),
    weight: f32,
    silver: f32,
    latent: f32,
    tint: [f32; 3],
}

struct Ink {
    cut: bool,
    /// Weaker salt, where three layers lie on each other.
    quiet: f32,
    bleached: f32,
    fixed: f32,
    dyed: bool,
}

impl Speck {
    /// Into a band of the picture that starts at row `first`.
    fn draw(&self, rows: &mut [[f32; 3]], w: usize, first: usize, ink: &Ink) {
        let span = |m: f32, r: f32, n: usize| {
            let edge = |v: f32| v.clamp(0.0, n as f32) as usize;
            edge(m - 1.12 * r - 1.0)..edge((m + 1.12 * r + 1.0).ceil())
        };
        let small = step(0.8, 5.0, self.rx);
        let pale = blend(SALT, self.tint, if ink.cut { 0.5 } else { 0.34 * small });
        // How far the black part reaches from where it began, so that it covers the crystal's share of silver.
        let k = self.silver;
        let reach = if ink.cut { k * (1.0 + 0.5 * k) } else { 0.91 * k.sqrt() * (1.0 + 0.65 * k * k) };
        let (sin, cos) = self.turn;
        for y in span(self.y - first as f32, self.ry, rows.len() / w) {
            for x in span(self.x, self.rx, w) {
                let (dx, dy) = (x as f32 + 0.5 - self.x, (y + first) as f32 + 0.5 - self.y);
                let (u, v) = ((dx * cos + dy * sin) / self.rx, (dy * cos - dx * sin) / self.ry);
                // Distance from the centre, 1 at the edge, and the width of a pixel in it. Flat silver bromide crystals are hexagons.
                let (d, soft) = if !ink.cut {
                    (u.abs().max(u.abs() * 0.5 + v.abs() * 0.866_025_4) / 0.866, 1.3 / self.rx)
                } else if u.abs() > v.abs() {
                    (u.abs(), 1.0 / self.rx)
                } else {
                    (v.abs(), 1.0 / self.ry)
                };
                let inside = 1.0 - step(1.0 - soft, 1.0 + 0.2 * soft, d);
                if inside < 0.004 {
                    continue;
                }
                let away = (u - self.from.0).hypot(v - self.from.1);
                let far = if ink.cut { (u - self.from.0).abs() } else { away };
                let edge = soft.max(0.03);
                let silver = if k > 0.995 {
                    1.0
                } else if k > 0.0 {
                    1.0 - step(reach - edge, reach + edge, far)
                } else {
                    0.0
                };
                let rim = step(1.0 - 2.4 * soft, 1.0 - 1.2 * soft, d);
                let salt = (0.34 + (0.17 + 0.5 * rim - 0.34) * small) * ink.quiet;
                let black = silver * (1.0 - ink.bleached);
                let glow = self.latent * (1.0 - silver) * step((2.2 / self.rx).max(0.2), 0.0, away);
                let colour = blend(blend(pale, SILVER, black), SPECK, glow);
                let cover = (salt + (if ink.cut { 0.96 } else { 0.9 } - salt) * black).max(glow);
                let gone = ink.fixed * if ink.dyed { 1.0 } else { 1.0 - silver };
                let o = &mut rows[y * w + x];
                *o = blend(*o, colour, cover * inside * self.weight * (1.0 - gone));
            }
        }
    }
}
