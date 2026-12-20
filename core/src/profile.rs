//! Film, paper, print-film and scanner profiles: one JSON format for all (5).

use crate::spectra::{N, illuminant};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Debug, Clone, Deserialize)]
pub struct Profile {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub maker: String,
    pub kind: String,
    pub process: String,
    pub polarity: Polarity,
    pub view: Viewing,
    #[serde(default)]
    pub iso: Option<f64>,
    #[serde(default)]
    pub h_mid: Option<f64>,
    pub balance_illuminant: String,
    #[serde(default)]
    pub default_print: Option<String>,
    /// Print materials: luminance a grey card is printed to, relative to the blank material. Without it, L* 50.
    #[serde(default)]
    pub grey_card: Option<f64>,
    /// Top to bottom in the film. One or three.
    pub layers: Vec<Layer>,
    pub dmin: Vec<f64>,
    #[serde(default)]
    pub base: Option<Base>,
    /// The first is normal processing.
    pub developments: Vec<Development>,
    /// Developers this film can be processed in, with the published time. Empty for print materials and processes no one can do at home.
    #[serde(default)]
    pub baths: Vec<Bath>,
    pub coupling: Coupling,
    #[serde(default)]
    pub grain: Option<Grain>,
    /// Cycles per mm at which every layer's `mtf` is given.
    #[serde(default)]
    pub mtf_cycles: Vec<f64>,
    pub quality: String,
    #[serde(default)]
    pub sources: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Polarity {
    Negative,
    Reversal,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Viewing {
    Transmission,
    Reflection,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Layer {
    pub name: String,
    pub log_sensitivity: Vec<f64>,
    pub dye: Vec<f64>,
    /// Share of contrast left after light scatters in the emulsion, at `Profile::mtf_cycles`. Empty: no scatter.
    #[serde(default)]
    pub mtf: Vec<f64>,
    /// Light returning from the back of the base, relative to the light from above.
    #[serde(default)]
    pub halation: f64,
    /// Density that returning light passes twice: an antihalation layer or a tinted base.
    #[serde(default)]
    pub back_density: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Base {
    pub thickness_um: f64,
    pub index: f64,
    #[serde(default)]
    pub backing: Backing,
}

/// What lies behind the base.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backing {
    #[default]
    Air,
    /// Black carbon layer of cinema film.
    Remjet,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Development {
    pub name: String,
    /// Exposure index this development is meant for, when it differs from the box speed.
    #[serde(default)]
    pub ei: Option<f64>,
    #[serde(default)]
    pub note: Option<String>,
    pub layers: Vec<DevLayer>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DevLayer {
    /// One per emulsion: crystals of one size.
    pub sublayers: Vec<Sublayer>,
    /// Share of crystals that develop without light.
    #[serde(default)]
    pub fog: f64,
    /// How far developed crystals use up the coupler around them: 0 for a silver image, about 1 to 3 for colour.
    #[serde(default)]
    pub exhaustion: f64,
    /// Factor on the grain variance from 3 decades below mid grey to 3 above, for films whose grain is published at every exposure.
    #[serde(default)]
    pub grain_trim: Vec<f64>,
}

/// Values in `grain_trim`, one every 0.1 decades.
pub const TRIM: usize = 61;

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Sublayer {
    pub amount: f64,
    pub center: f64,
    pub width: f64,
    #[serde(default)]
    pub grains_per_um2: Option<f64>,
    /// Mean diameter of this emulsion's crystals.
    #[serde(default)]
    pub diameter_um: Option<f64>,
}

/// A developer and how it works on this film; see chemistry.rs.
#[derive(Debug, Clone, Deserialize)]
pub struct Bath {
    pub name: String,
    pub minutes: f64,
    pub celsius: f64,
    /// Activation energy of development, and how much more that of fog is, kJ/mol.
    pub energy: f64,
    #[serde(default)]
    pub fog_energy: f64,
    /// How steeply the start of development depends on the photons caught.
    pub order: f64,
    /// Normal development times until a crystal is used up.
    pub life: f64,
    /// Minutes the developer takes to soak in.
    pub lag: f64,
    /// Rate at which unexposed crystals start, per normal time.
    pub fog: f64,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Coupling {
    pub matrix: Vec<Vec<f64>>,
    pub sigma_um: f64,
    /// Share of the interaction that spreads sideways by sigma_um. The rest acts on the spot.
    #[serde(default = "one")]
    pub spread: f64,
}

fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct Grain {
    /// Crystals per layer relative to `grains_per_um2`, as the crystal-by-crystal simulation needs them. Found by filmprof/crystal_counts.py.
    #[serde(default)]
    pub count: Vec<f64>,
}

impl Profile {
    pub fn parse(text: &str) -> Result<Profile, String> {
        let p: Profile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        p.check()?;
        Ok(p)
    }

    fn check(&self) -> Result<(), String> {
        let n = self.layers.len();
        let fail = |m: String| Err(m);
        if self.schema != 1 {
            return fail(format!("unknown schema {}", self.schema));
        }
        if n != 1 && n != 3 {
            return fail(format!("{n} layers, expected 1 or 3"));
        }
        if self.kind != "film" && self.kind != "print" {
            return fail(format!("unknown kind {:?}", self.kind));
        }
        let spectrum = |what: &str, v: &[f64]| {
            if v.len() != N {
                return Err(format!("{what}: {} values, expected {N}", v.len()));
            }
            if v.iter().any(|x| !x.is_finite()) { Err(format!("{what}: not a finite number")) } else { Ok(()) }
        };
        spectrum("dmin", &self.dmin)?;
        let in_range = |v: f64, lo: f64, hi: f64| v.is_finite() && v >= lo && v <= hi;
        for l in &self.layers {
            spectrum("log_sensitivity", &l.log_sensitivity)?;
            spectrum("dye", &l.dye)?;
            if !in_range(l.halation, 0.0, 10.0) || !in_range(l.back_density, 0.0, 10.0) {
                return fail(format!("{}: halation out of range", l.name));
            }
            if !l.mtf.is_empty() && (l.mtf.len() != self.mtf_cycles.len() || l.mtf.len() < 4 || l.mtf.iter().any(|v| !in_range(*v, 0.0, 1.0))) {
                return fail(format!("{}: sharpness must be 0 to 1 at every one of the profile's frequencies", l.name));
            }
        }
        if self.mtf_cycles.first().is_some_and(|f| !in_range(*f, 1e-3, 1e4)) || self.mtf_cycles.windows(2).any(|w| !(w[1] > w[0])) {
            return fail("sharpness frequencies must rise".into());
        }
        if illuminant(&self.balance_illuminant).is_none() {
            return fail(format!("unknown illuminant {:?}", self.balance_illuminant));
        }
        if self.h_mid.is_none() && self.iso.is_none() {
            return fail("needs h_mid or iso".into());
        }
        if [self.h_mid, self.iso].into_iter().flatten().any(|v| !in_range(v, 1e-9, 1e9)) {
            return fail("h_mid and iso must be positive".into());
        }
        if self.grey_card.is_some_and(|v| !in_range(v, 0.01, 0.9)) {
            return fail("grey_card must be between 0.01 and 0.9".into());
        }
        if self.coupling.matrix.len() != n || self.coupling.matrix.iter().any(|r| r.len() != n || r.iter().any(|v| !in_range(*v, -10.0, 10.0))) {
            return fail(format!("coupling matrix must be {n} x {n}"));
        }
        if !in_range(self.coupling.sigma_um, 0.0, 10000.0) || !in_range(self.coupling.spread, 0.0, 1.0) {
            return fail("coupling sigma or spread out of range".into());
        }
        if self.base.is_some_and(|b| !in_range(b.thickness_um, 1.0, 10000.0) || !in_range(b.index, 1.01, 4.0)) {
            return fail("base thickness or index out of range".into());
        }
        if self.grain.as_ref().is_some_and(|g| g.count.iter().any(|v| !in_range(*v, 0.01, 100.0))) {
            return fail("grain values out of range".into());
        }
        if self.developments.is_empty() {
            return fail("no developments".into());
        }
        for d in &self.developments {
            if d.layers.len() != n {
                return fail(format!("development {:?}: {} layers, expected {n}", d.name, d.layers.len()));
            }
            if d.ei.is_some_and(|v| !in_range(v, 0.01, 1e7)) {
                return fail(format!("development {:?}: bad ei", d.name));
            }
            for s in d.layers.iter().flat_map(|l| &l.sublayers) {
                let grains = s.grains_per_um2.is_none_or(|g| in_range(g, 1e-9, 1e9)) && s.diameter_um.is_none_or(|d| in_range(d, 1e-3, 100.0));
                if !in_range(s.amount, 0.0, 100.0) || !s.center.is_finite() || !in_range(s.width, 1e-3, 100.0) || !grains {
                    return fail(format!("development {:?}: sublayer needs a positive amount, width and grain count", d.name));
                }
            }
            if d.layers.iter().any(|l| !in_range(l.fog, 0.0, 0.9) || !in_range(l.exhaustion, 0.0, 20.0)) {
                return fail(format!("development {:?}: fog or exhaustion out of range", d.name));
            }
            if d.layers.iter().any(|l| !l.grain_trim.is_empty() && (l.grain_trim.len() != TRIM || l.grain_trim.iter().any(|v| !in_range(*v, 0.0, 100.0)))) {
                return fail(format!("development {:?}: grain trim needs {TRIM} positive values", d.name));
            }
            if d.layers.iter().any(|l| l.sublayers.is_empty() || l.sublayers.iter().map(|s| s.amount).sum::<f64>() <= 0.0) {
                return fail(format!("development {:?}: empty layer", d.name));
            }
        }
        for b in &self.baths {
            let ok = in_range(b.minutes, 0.1, 600.0)
                && in_range(b.celsius, 5.0, 60.0)
                && in_range(b.energy, 0.0, 300.0)
                && in_range(b.fog_energy, 0.0, 600.0)
                && in_range(b.order, 0.1, 10.0)
                && in_range(b.life, 0.1, 100.0)
                && in_range(b.lag, 0.0, 0.9 * b.minutes)
                && in_range(b.fog, 0.0, 1.0);
            if !ok {
                return fail(format!("developer {:?}: value out of range", b.name));
            }
        }
        for i in 0..self.developments.len() {
            crate::bake::Material::new(self, i, 1.0)?;
        }
        Ok(())
    }

    pub fn is_bw(&self) -> bool {
        self.layers.len() == 1
    }
}

/// All profiles found on disk. Broken files are listed with their error and skipped.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub films: Vec<Profile>,
    pub prints: Vec<Profile>,
    pub errors: Vec<(String, String)>,
}

impl Library {
    /// `dir` holds `film/` and `print/`.
    pub fn load(dir: &Path) -> Library {
        let mut lib = Library::default();
        for kind in ["film", "print"] {
            let folder = dir.join(kind);
            let entries = match fs::read_dir(&folder) {
                Ok(e) => e,
                Err(e) => {
                    lib.errors.push((folder.display().to_string(), e.to_string()));
                    continue;
                }
            };
            for path in entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let parsed = fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Profile::parse(&t)).and_then(|p| {
                    if p.kind != kind { Err(format!("kind {:?} in the {kind} folder", p.kind)) } else { Ok(p) }
                });
                match parsed {
                    Ok(p) if lib.find(&p.id).is_some() => lib.errors.push((name, format!("duplicate id {}", p.id))),
                    Ok(p) if kind == "film" => lib.films.push(p),
                    Ok(p) => lib.prints.push(p),
                    Err(e) => lib.errors.push((name, e)),
                }
            }
        }
        let key = |p: &Profile| (p.maker.clone(), p.name.clone());
        lib.films.sort_by_key(key);
        lib.prints.sort_by_key(key);
        lib
    }

    pub fn find(&self, id: &str) -> Option<&Profile> {
        self.films.iter().chain(&self.prints).find(|p| p.id == id)
    }

    /// Print materials a film can be printed on: colour on colour, black-and-white on black-and-white or a scan.
    pub fn prints_for<'a>(&'a self, film: &Profile) -> Vec<&'a Profile> {
        if film.polarity == Polarity::Reversal {
            return Vec::new();
        }
        self.prints.iter().filter(|p| p.is_bw() == film.is_bw()).collect()
    }
}
