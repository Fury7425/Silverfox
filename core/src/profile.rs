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
    /// Top to bottom in the film. One or three.
    pub layers: Vec<Layer>,
    pub dmin: Vec<f64>,
    #[serde(default)]
    pub base: Option<Base>,
    /// The first is normal processing.
    pub developments: Vec<Development>,
    pub coupling: Coupling,
    #[serde(default)]
    pub grain: Option<Grain>,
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
    #[serde(default)]
    pub scatter: Option<Scatter>,
    #[serde(default)]
    pub halation: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Scatter {
    pub amount: f64,
    pub sigma_um: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Base {
    pub thickness_um: f64,
    pub index: f64,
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
    pub sublayers: Vec<Sublayer>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Sublayer {
    pub amount: f64,
    pub center: f64,
    pub width: f64,
    #[serde(default)]
    pub grains_per_um2: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Coupling {
    pub matrix: Vec<Vec<f64>>,
    pub sigma_um: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Grain {
    pub uniformity: f64,
    pub cloud_um: f64,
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
            if l.scatter.is_some_and(|s| !in_range(s.amount, 0.0, 1.0) || !in_range(s.sigma_um, 0.0, 1000.0)) || !in_range(l.halation, 0.0, 10.0) {
                return fail(format!("{}: scatter or halation out of range", l.name));
            }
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
        if self.coupling.matrix.len() != n || self.coupling.matrix.iter().any(|r| r.len() != n || r.iter().any(|v| !in_range(*v, -10.0, 10.0))) {
            return fail(format!("coupling matrix must be {n} x {n}"));
        }
        if !in_range(self.coupling.sigma_um, 0.0, 10000.0) {
            return fail("coupling sigma out of range".into());
        }
        if self.base.is_some_and(|b| !in_range(b.thickness_um, 1.0, 10000.0) || !in_range(b.index, 1.01, 4.0)) {
            return fail("base thickness or index out of range".into());
        }
        if self.grain.is_some_and(|g| !in_range(g.uniformity, 0.0, 1.0) || !in_range(g.cloud_um, 0.0, 1000.0)) {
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
                let grains = s.grains_per_um2.is_none_or(|g| in_range(g, 1e-9, 1e9));
                if !in_range(s.amount, 0.0, 100.0) || !s.center.is_finite() || !in_range(s.width, 1e-3, 100.0) || !grains {
                    return fail(format!("development {:?}: sublayer needs a positive amount, width and grain count", d.name));
                }
            }
            if d.layers.iter().any(|l| l.sublayers.is_empty() || l.sublayers.iter().map(|s| s.amount).sum::<f64>() <= 0.0) {
                return fail(format!("development {:?}: empty layer", d.name));
            }
        }
        for i in 0..self.developments.len() {
            crate::bake::Material::new(self, i, 0.0, 1.0)?;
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
