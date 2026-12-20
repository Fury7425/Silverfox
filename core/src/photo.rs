//! Photo files to linear scene light: Rec.2020 where (1,1,1) is perfect white in daylight (4.1).

use crate::{
    bake::decode,
    render::View,
    spectra::{M3, MID, P3, REC2020, SRGB, apply, inv, mul, rgb_to_xyz},
};
#[cfg(feature = "raw")]
use crate::spectra::{V3, cie, scene_to_xyz55, white};
use image::{DynamicImage, ImageDecoder, ImageReader};
#[cfg(feature = "raw")]
use rawler::{
    decoders::RawDecodeParams,
    imgop::{
        develop::{Intermediate, ProcessingStep, RawDevelop},
        xyz::Illuminant,
    },
    rawsource::RawSource,
};
use rayon::prelude::*;
#[cfg(feature = "raw")]
use std::panic;
use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

/// Where a correctly metered mid grey sits below sensor saturation: 10 / 78, from ISO 12232's saturation speed.
#[cfg(feature = "raw")]
const RAW_MID: f64 = 10.0 / 78.0;

const RAW_EXT: &[&str] = &[
    "3fr", "ari", "arw", "cr2", "cr3", "crw", "dcr", "dcs", "dng", "erf", "fff", "iiq", "kdc", "mef", "mos", "mrw", "nef", "nrw", "orf", "ori", "pef", "raf",
    "raw", "rw2", "rwl", "srw", "x3f",
];
const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "tif", "tiff"];

#[derive(Clone)]
pub struct Photo {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[f32; 3]>,
    /// Long side of the full photo in pixels of this copy; fixes the scale on film.
    full: usize,
    x0: usize,
    y0: usize,
    /// Scene value where the camera clipped.
    pub clip: f32,
    /// Scene RGB to the channels that clipped: the file's own colour space, or the camera's sensor.
    channels: [[f32; 3]; 3],
    /// Scene colour of the light the camera measured. (1,1,1) for finished pictures, which are already corrected.
    pub light: [f32; 3],
    pub raw: bool,
    id: u64,
}

fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn is_raw_extension(path: &Path) -> bool {
    RAW_EXT.contains(&extension(path).as_str())
}

pub fn is_supported(path: &Path) -> bool {
    let e = extension(path);
    (cfg!(feature = "raw") && RAW_EXT.contains(&e.as_str())) || IMAGE_EXT.contains(&e.as_str())
}

impl Photo {
    pub fn new(w: usize, h: usize, rgb: Vec<[f32; 3]>) -> Photo {
        assert_eq!(rgb.len(), w * h);
        Photo { w, h, rgb, full: w.max(h), x0: 0, y0: 0, clip: 1.0, channels: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], light: [1.0; 3], raw: false, id: new_id() }
    }

    pub fn load(path: &Path) -> Result<Photo, String> {
        if is_raw_extension(path) {
            #[cfg(feature = "raw")]
            {
                // The RAW decoder can panic on unusual files; that must not take the app down.
                let path = path.to_owned();
                panic::catch_unwind(move || load_raw(&path)).unwrap_or_else(|_| Err("this RAW format is not supported".into()))
            }
            #[cfg(not(feature = "raw"))]
            {
                Err("RAW files are not supported in this build".into())
            }
        } else {
            load_image(path)
        }
    }

    /// Decode an already-constructed image decoder using EXIF orientation, ICC colour recognition, and linear Rec.2020 conversion.
    pub fn from_decoder<D: ImageDecoder>(mut dec: D) -> Result<Photo, image::ImageError> {
        let orientation = dec.orientation()?;
        let icc = dec.icc_profile().ok().flatten().unwrap_or_default();
        let mut im = DynamicImage::from_decoder(dec)?;
        im.apply_orientation(orientation);
        Ok(Photo::from_oriented_image(im, &icc))
    }

    /// Convert an already-oriented image with optional ICC profile bytes to linear Rec.2020 scene light.
    pub fn from_oriented_image(im: DynamicImage, icc: &[u8]) -> Photo {
        let im = im.into_rgb32f();
        let (w, h) = (im.width() as usize, im.height() as usize);

        // ponytail: recognises the two common wide spaces by name; anything else is read as sRGB. A full ICC engine if that bites.
        let named = |n: &str| {
            let wide: Vec<u8> = n.bytes().flat_map(|b| [0, b]).collect();
            icc.windows(n.len()).any(|s| s == n.as_bytes()) || icc.windows(wide.len()).any(|s| s == wide)
        };
        const ADOBE: [[f64; 2]; 3] = [[0.64, 0.33], [0.21, 0.71], [0.15, 0.06]];
        let (primaries, adobe) = if named("Display P3") { (&P3, false) } else if named("Adobe RGB") { (&ADOBE, true) } else { (&SRGB, false) };
        let m = mul(&inv(&rgb_to_xyz(&REC2020)), &rgb_to_xyz(primaries));
        let curve: Vec<f32> = (0..=4096).map(|i| i as f64 / 4096.0).map(|v| (if adobe { v.powf(563.0 / 256.0) } else { decode(v) }) as f32).collect();
        let linear = |v: f32| {
            let t = v.clamp(0.0, 1.0) * 4096.0;
            let i = (t as usize).min(4095);
            curve[i] + (curve[i + 1] - curve[i]) * (t - i as f32)
        };
        let rgb = im.into_raw().par_chunks_exact(3).map(|c| transform(&m, [linear(c[0]), linear(c[1]), linear(c[2])])).collect();
        Photo { channels: single(&inv(&m)), ..Photo::new(w, h, rgb) }
    }

    pub fn view(&self) -> View<'_> {
        View {
            w: self.w,
            h: self.h,
            rgb: &self.rgb,
            px_um_per_mm: 1000.0 / self.full as f64,
            x0: self.x0,
            y0: self.y0,
            clip: self.clip,
            channels: self.channels,
            light: self.light,
            id: self.id,
        }
    }

    /// Smaller copy by area averaging, which keeps light energy right. Never enlarges.
    pub fn resized(&self, long_side: usize) -> Photo {
        let long = self.w.max(self.h);
        if long <= long_side {
            return self.clone();
        }
        let k = long as f64 / long_side as f64;
        let (w, h) = (((self.w as f64 / k).round() as usize).max(1), ((self.h as f64 / k).round() as usize).max(1));
        let span = |i: usize, n: usize, src: usize| {
            let a = i * src / n;
            a..((i + 1) * src / n).max(a + 1)
        };
        let mut rgb = vec![[0f32; 3]; w * h];
        rgb.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, out) in row.iter_mut().enumerate() {
                let (xs, ys) = (span(x, w, self.w), span(y, h, self.h));
                let count = (xs.len() * ys.len()) as f32;
                for sy in ys {
                    for c in &self.rgb[sy * self.w + xs.start..sy * self.w + xs.end] {
                        for i in 0..3 {
                            out[i] += c[i] / count;
                        }
                    }
                }
            }
        });
        Photo { w, h, rgb, full: ((self.full as f64 / k).round() as usize).max(1), x0: 0, y0: 0, id: new_id(), ..*self }
    }

    /// A full-resolution cut-out that remembers its place on the film.
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Photo {
        let (x, y) = (x.min(self.w - 1), y.min(self.h - 1));
        let (w, h) = (w.clamp(1, self.w - x), h.clamp(1, self.h - y));
        let rgb = (y..y + h).flat_map(|r| self.rgb[r * self.w + x..r * self.w + x + w].iter().copied()).collect();
        Photo { w, h, rgb, x0: self.x0 + x, y0: self.y0 + y, id: new_id(), ..*self }
    }

    /// Exposure change that puts the picture's centre-weighted average brightness on mid grey, like a light meter.
    pub fn metered_ev(&self) -> f64 {
        let y = rgb_to_xyz(&REC2020)[1];
        let (cx, cy) = (self.w as f64 / 2.0, self.h as f64 / 2.0);
        let (sum, weight) = self
            .rgb
            .par_iter()
            .enumerate()
            .step_by(7)
            .map(|(i, c)| {
                let (dx, dy) = (((i % self.w) as f64 - cx) / cx, ((i / self.w) as f64 - cy) / cy);
                let w = (-(dx * dx + dy * dy) * 1.5).exp();
                let l = (0..3).map(|k| y[k] * c[k] as f64).sum::<f64>().max(1e-5);
                (w * l.log2(), w)
            })
            .reduce(|| (0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        (MID.log2() - sum / weight).clamp(-4.0, 4.0)
    }

    /// Apply an EXIF orientation given as (transpose, flip horizontally, flip vertically), flips first.
    #[cfg(feature = "raw")]
    fn oriented(self, (transpose, flip_x, flip_y): (bool, bool, bool)) -> Photo {
        if !(transpose || flip_x || flip_y) {
            return self;
        }
        let (sw, sh) = (self.w, self.h);
        let (w, h) = if transpose { (sh, sw) } else { (sw, sh) };
        let mut rgb = vec![[0f32; 3]; w * h];
        rgb.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, out) in row.iter_mut().enumerate() {
                let (a, b) = if transpose { (y, x) } else { (x, y) };
                let (a, b) = (if flip_x { sw - 1 - a } else { a }, if flip_y { sh - 1 - b } else { b });
                *out = self.rgb[b * sw + a];
            }
        });
        Photo { w, h, rgb, ..self }
    }
}

/// Finished pictures: undo the transfer curve. Less accurate than RAW, because the camera's own look is baked in.
fn load_image(path: &Path) -> Result<Photo, String> {
    let text = |e: image::ImageError| e.to_string();
    let reader = ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?;
    let dec = reader.into_decoder().map_err(text)?;
    Photo::from_decoder(dec).map_err(text)
}

fn single(m: &M3) -> [[f32; 3]; 3] {
    m.map(|r| r.map(|v| v as f32))
}

#[inline]
fn transform(m: &M3, c: [f32; 3]) -> [f32; 3] {
    apply(m, c.map(|v| v as f64)).map(|v| v.max(0.0) as f32)
}

#[cfg(feature = "raw")]
fn load_raw(path: &Path) -> Result<Photo, String> {
    let text = |e: rawler::RawlerError| e.to_string();
    let src = RawSource::new(path).map_err(|e| e.to_string())?;
    let decoder = rawler::get_decoder(&src).map_err(text)?;
    let wanted = RawDecodeParams::default();
    let raw = decoder.raw_image(&src, &wanted, false).map_err(text)?;
    let meta = decoder.raw_metadata(&src, &wanted).map_err(text)?;
    // Stop before rawler's own colour steps: white balance must be fixed daylight, never the camera's choice.
    // ponytail: demosaic is rawler's PPG (bilinear on X-Trans). Write a better one if fine detail disappoints.
    let steps = [ProcessingStep::Rescale, ProcessingStep::Demosaic, ProcessingStep::FujiRotate, ProcessingStep::CropActiveArea, ProcessingStep::CropDefault];
    let pixels = RawDevelop::new_with(&steps).develop_intermediate(&raw).map_err(text)?;

    let gain = MID / RAW_MID;
    let (w, h, rgb, light, channels) = match pixels {
        Intermediate::Monochrome(p) => (p.width, p.height, p.data.par_iter().map(|v| [(*v as f64 * gain) as f32; 3]).collect(), [1.0; 3], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
        Intermediate::FourColor(_) => return Err("cameras with four sensor colours are not supported".into()),
        Intermediate::ThreeColor(p) => {
            let find = [Illuminant::D65, Illuminant::D55, Illuminant::D50, Illuminant::D75, Illuminant::Daylight, Illuminant::FineWeather, Illuminant::Flash, Illuminant::C, Illuminant::B, Illuminant::A];
            let (_, c) = raw.color_matrix_find_first(find).filter(|(_, c)| c.len() >= 9).ok_or("no colour data for this camera")?;
            let cam: M3 = std::array::from_fn(|i| std::array::from_fn(|j| c[i * 3 + j] as f64));
            let day = apply(&cam, white(&cie().d55));
            if day.iter().any(|v| !(*v > 1e-6)) {
                return Err("unusable colour data for this camera".into());
            }
            // Fixed daylight balance, relative to green.
            let wb: V3 = std::array::from_fn(|i| day[1] / day[i]);
            let balanced: M3 = std::array::from_fn(|i| std::array::from_fn(|j| cam[i][j] / day[i]));
            let m = mul(&inv(scene_to_xyz55()), &inv(&balanced));
            let shot = raw.wb_coeffs;
            let light = if shot[..3].iter().all(|v| v.is_finite() && *v > 0.0) {
                let l = apply(&m, std::array::from_fn(|i| wb[i] / shot[i] as f64));
                let y = rgb_to_xyz(&REC2020)[1];
                let lum = y[0] * l[0] + y[1] * l[1] + y[2] * l[2];
                l.map(|v| (v / lum).clamp(0.05, 20.0) as f32)
            } else {
                [1.0; 3]
            };
            let rgb = p.data.par_iter().map(|c| transform(&m, rebuild_highlights(*c, wb)).map(|v| v * gain as f32)).collect();
            // Undo the white balance as well: the sensor clips before it.
            let back = inv(&m);
            let channels: M3 = std::array::from_fn(|i| back[i].map(|v| v / wb[i]));
            (p.width, p.height, rgb, light, single(&channels))
        }
    };
    let turn = meta.exif.orientation.map_or(raw.orientation, rawler::Orientation::from_u16);
    let photo = Photo { clip: gain as f32, channels, light, raw: true, ..Photo::new(w, h, rgb) };
    Ok(photo.oriented(turn.to_flips()))
}

/// White-balance a sensor pixel. A clipped channel is estimated from the others; where all are clipped the result is neutral.
#[cfg(feature = "raw")]
fn rebuild_highlights(c: [f32; 3], wb: V3) -> [f32; 3] {
    let v: [f32; 3] = std::array::from_fn(|i| c[i] * wb[i] as f32);
    let clipped = c.map(|x| {
        let t = ((x - 0.92) / 0.07).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    });
    let all = clipped[0].min(clipped[1]).min(clipped[2]);
    if clipped == [0.0; 3] {
        return v;
    }
    let mean = (v[0] + v[1] + v[2]) / 3.0;
    std::array::from_fn(|i| {
        let (mut sum, mut weight) = (1e-4 * mean, 1e-4);
        for k in (0..3).filter(|k| *k != i) {
            sum += v[k] * (1.0 - clipped[k]);
            weight += 1.0 - clipped[k];
        }
        let guess = v[i].max(sum / weight);
        v[i] + clipped[i] * (guess + all * (mean - guess) - v[i])
    })
}
