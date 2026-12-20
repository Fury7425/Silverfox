//! What a graphics card needs to draw what `Live::picture` draws: plain numbers, no graphics code. `Live` stays the reference.
//!
//! `Exposed` is the slow part and changes with the photo, film, frame size, filter, highlight recovery, halation and neutral light. `Tables` is
//! the fast part and follows everything else.
//!
//! Left out against `Live`: the inhibitor that wanders in from around a place, which sharpens edges a little.

use crate::{
    Photo,
    bake::{Cube, Material, Positive, STOP, Space},
    live::{Course, SLIDE_SECOND, STEPS},
    profile::Library,
    render::{Params, bake, expose, print_for},
    spectra::MID,
};

/// Points of each curve.
pub const POINTS: usize = 512;
/// Curves per step, see `Tables::curves`.
pub const ROWS: usize = 5;

/// Light on the layers after scatter and halation.
pub struct Exposed {
    pub w: usize,
    pub h: usize,
    /// Film per point.
    pub cell_um: f64,
    pub frame_um: (f64, f64),
    /// Log10 of the light on each layer, where a grey card gives 0. Add `Tables::ev_log` for log exposure. Unused layers are 0.
    pub light: Vec<[f32; 3]>,
    /// Colour of the light the camera saw, which the print may be balanced for.
    camera: [f32; 3],
}

impl Exposed {
    pub fn new(lib: &Library, photo: &Photo, p: &Params) -> Result<Exposed, String> {
        let film = lib.films.iter().find(|f| f.id == p.film).ok_or_else(|| format!("unknown film {:?}", p.film))?;
        if photo.rgb.is_empty() {
            return Err("empty picture".into());
        }
        let view = photo.view();
        let cell_um = view.px_um_per_mm * p.frame_mm;
        let table = Material::new(film, 0, 0.0)?.exposure_table(p.filter);
        let layers = expose(film, &table, view, p, cell_um, &[]);
        let grey = MID.log10() as f32;
        let light = (0..photo.w * photo.h).map(|k| std::array::from_fn(|i| layers.get(i).map_or(0.0, |e| e[k].max(1e-6).log10() - grey))).collect();
        Ok(Exposed { w: photo.w, h: photo.h, cell_um, frame_um: (photo.w as f64 * cell_um, photo.h as f64 * cell_um), light, camera: photo.light })
    }
}

/// Crystals of one size in one layer. Lengths in um.
#[derive(Debug, Clone, Copy)]
pub struct ClassRow {
    /// For the hash, see `live::hashed`.
    pub id: u32,
    pub layer: u32,
    pub coat: u32,
    /// Per um^2, and width of a cell that holds 6 of them on average.
    pub number: f32,
    pub cell: f32,
    pub diameter: f32,
    /// Exposure that develops half of them normally, as row 4 of the last step gives it.
    pub center: f32,
    /// Factor on the light by which this development lets more in.
    pub reach: f32,
    /// Share of its coat's coupler that one crystal per um^2 asks for.
    pub part: f32,
    /// Share that develops without light.
    pub fog: f32,
    /// Heights above the film base between which they lie.
    pub low: f32,
    pub high: f32,
    pub cloud_um: f32,
}

/// Dye of one coat: full * (1 - exp(-exhaustion * x)) / (1 - exp(-exhaustion)), where x sums `ClassRow::part` over the crystals per um^2.
#[derive(Debug, Clone, Copy)]
pub struct CoatRow {
    pub layer: u32,
    pub coat: u32,
    pub full: f32,
    pub exhaustion: f32,
    pub cloud_um: f32,
}

/// Everything else. The film after k tenths of its development is step k, 0 to 10.
pub struct Tables {
    pub layers: usize,
    pub slide: bool,
    /// Makes dye, so the silver is only a step on the way.
    pub dyed: bool,
    /// Whether the development can be followed. If not, only the last step holds curves, and there are no crystals.
    pub watchable: bool,
    /// The positive is a scan, not a print.
    pub scan: bool,
    pub ev_log: f32,
    /// Brightness of the lamp under the finished film.
    pub lamp: f32,
    pub amax: [f32; 3],
    /// Area of all crystals per area of film, and mean area of one in um^2, per layer.
    pub area: [f32; 3],
    pub clump: [f32; 3],
    /// Mean width of the dye clouds.
    pub cloud_um: f32,
    /// First and last log exposure of `curves`.
    pub axis: (f32, f32),
    /// Step, then row, then `POINTS` even exposures; a value per layer. Row 0: development to multiply with `matrix`, by the arriving light. What
    /// remains of the arriving light after taking the sum off is where the others are read: 1 development, 2 grain (variance times area in um^2),
    /// 3 area of silver, 4 the exposure at which the layer effectively develops.
    pub curves: Vec<[f32; 4]>,
    /// How much row 0 of the second index holds the layer of the first index back.
    pub matrix: [[[f32; 3]; 3]; STEPS + 1],
    /// Dye to its colour on a light table, display values.
    pub film: Cube,
    pub positive: Positive,
    pub classes: Vec<ClassRow>,
    pub coats: Vec<CoatRow>,
    /// Development time of the first bath, 1 being normal, and the life of a crystal in it. After a share `run` of the minutes the clock stands at
    /// max(run * (end + lag) - lag, 0).
    pub end: f32,
    pub lag: f32,
    pub life: f32,
    /// Rate at which a crystal starts: fog_rate + (photons / 6.5)^order * ln 2.
    pub order: f32,
    pub fog_rate: f32,
    pub minutes: f64,
    /// In the second developer of a slide, or 0.
    pub second_minutes: f64,
    /// The minutes are worked out, because the chosen development is published without a time.
    pub about: bool,
}

impl Tables {
    pub fn new(lib: &Library, e: &Exposed, p: &Params) -> Result<Tables, String> {
        let film = lib.films.iter().find(|f| f.id == p.film).ok_or_else(|| format!("unknown film {:?}", p.film))?;
        let light = if p.print_light == crate::PrintLight::Camera && !p.neutral_light { e.camera } else { [1.0; 3] };
        let baked = bake(lib, film, p, light, Space::Srgb, false)?;
        let m = baked.film;
        let course = if film.baths.is_empty() { None } else { Some(Course::new(film, p, &m)?) };
        let ev_log = (m.h0 + STOP * p.ev) as f32;
        let axis = ((m.h0 - 4.0) as f32, (m.h0 + 4.0) as f32);

        let mut curves = vec![[0f32; 4]; (STEPS + 1) * ROWS * POINTS];
        let mut matrix = [[[0f32; 3]; 3]; STEPS + 1];
        for k in 0..=STEPS {
            let step = if k == 0 { None } else { course.as_ref().map(|c| &c.steps[k - 1]) };
            // Film whose development is not simulated still has a finished state.
            let (material, less) = match step {
                Some(s) => (Some(&s.film), s.less),
                None => ((k == STEPS).then_some(&m), 0.0),
            };
            if let Some(q) = material {
                matrix[k] = q.m.map(|r| r.map(|v| v as f32));
            }
            for n in 0..POINTS {
                let x = axis.0 + (axis.1 - axis.0) * n as f32 / (POINTS - 1) as f32;
                let at = |row: usize| (k * ROWS + row) * POINTS + n;
                for i in 0..m.n {
                    let Some(q) = material else {
                        curves[at(4)][i] = x;
                        continue;
                    };
                    let felt = q.eff[i].at(x - less);
                    curves[at(0)][i] = q.p[i].at(x - less);
                    curves[at(1)][i] = q.p[i].at(felt) * step.and_then(|s| s.level.get(i)).map_or(1.0, |l| l.at(felt));
                    curves[at(2)][i] = q.grain[i].at(felt);
                    curves[at(3)][i] = step.map_or(0.0, |s| s.silver[i].at(felt));
                    curves[at(4)][i] = felt + less;
                }
            }
        }

        let table = m.light_table(Space::Srgb);
        let lamp = course.as_ref().map_or(1.0, |c| c.lamp(&table, e.w, e.h, &|k| (e.light[k].map(|v| v + ev_log), [0.0; 3])));
        let (mut classes, mut coats) = (Vec::new(), Vec::new());
        if let Some(c) = &course {
            for o in &c.coats {
                let cloud_um = o.cloud_um as f32;
                coats.push(CoatRow { layer: o.layer as u32, coat: o.coat as u32, full: o.full as f32, exhaustion: o.exhaustion as f32, cloud_um });
            }
            for q in &c.classes {
                classes.push(ClassRow {
                    id: q.id,
                    layer: q.layer as u32,
                    coat: q.coat as u32,
                    number: q.number as f32,
                    cell: q.cell as f32,
                    diameter: q.diameter as f32,
                    center: (q.center + c.less) as f32,
                    reach: q.reach as f32,
                    part: q.part as f32,
                    fog: q.fog as f32,
                    low: q.depth.0 as f32,
                    high: q.depth.1 as f32,
                    cloud_um: c.coats.iter().find(|o| (o.layer, o.coat) == (q.layer, q.coat)).map_or(1.0, |o| o.cloud_um as f32),
                });
            }
        }
        let cloud_um = if coats.is_empty() { 1.0 } else { coats.iter().map(|o| o.cloud_um).sum::<f32>() / coats.len() as f32 };
        let by_layer = |f: &dyn Fn(&Course) -> [f64; 3]| course.as_ref().map_or([0.0; 3], |c| f(c).map(|v| v as f32));
        Ok(Tables {
            layers: m.n,
            slide: m.reversal,
            dyed: m.n == 3 || film.process == "C-41",
            watchable: course.is_some(),
            scan: print_for(lib, film, p)?.is_some_and(|q| q.process == "Scan"),
            ev_log,
            lamp,
            amax: m.amax.map(|v| v as f32),
            area: by_layer(&|c| c.area),
            clump: by_layer(&|c| c.clump),
            cloud_um,
            axis,
            curves,
            matrix,
            film: table.colours(),
            positive: baked.finish.tables(),
            classes,
            coats,
            end: course.as_ref().map_or(1.0, |c| c.end as f32),
            lag: course.as_ref().map_or(0.0, |c| (c.minutes * c.pace - c.end) as f32),
            life: course.as_ref().map_or(1.0, |c| c.bath.life as f32),
            order: course.as_ref().map_or(1.0, |c| c.bath.order as f32),
            fog_rate: course.as_ref().map_or(0.0, |c| c.bath.fog as f32),
            minutes: course.as_ref().map_or(0.0, |c| c.minutes),
            second_minutes: if m.reversal && course.is_some() { SLIDE_SECOND } else { 0.0 },
            about: course.as_ref().is_some_and(|c| c.about),
        })
    }
}
