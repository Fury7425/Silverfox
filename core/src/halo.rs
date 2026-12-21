//! Scatter in the emulsion (4.2), as its measured sharpness curve, and halation (4.3), both in one Fourier transform.
//! Halation: light that passes the emulsion, reflects at the back of the film base and exposes the film again from below.
//! One bounce at angle t lands 2 x thickness x tan t away. Beyond about 42 degrees the base reflects everything,
//! so a bare base puts a bright ring around a dim disc. The light then bounces again, weaker and wider.

use crate::{
    blur::{mirror, transpose},
    profile::{Backing, Base},
};
use rayon::prelude::*;
use rustfft::{FftPlanner, num_complex::Complex};
use std::f64::consts::PI;

/// [inferred] Diffuse reflection of the undeveloped emulsion seen from the base, and of the camera's black pressure plate.
const EMULSION: f32 = 0.35;
const PLATE: f64 = 0.05;

/// Share of light that comes back, for a direction with this tangent to the upright. `density` is what it passes twice on its way.
fn back(tan: f64, base: &Base, density: f64) -> f64 {
    if base.backing == Backing::Remjet {
        return 0.01;
    }
    let n = base.index;
    let c1 = 1.0 / (1.0 + tan * tan).sqrt();
    let s = n * tan * c1;
    let r = if s >= 1.0 {
        1.0
    } else {
        let c2 = (1.0 - s * s).sqrt();
        let (rs, rp) = ((n * c1 - c2) / (n * c1 + c2), (c1 - n * c2) / (c1 + n * c2));
        (rs * rs + rp * rp) / 2.0
    };
    (r + (1.0 - r).powi(2) * PLATE / (1.0 - PLATE * r)) * 10f64.powf(-2.0 * density / c1)
}

/// How one layer's light spreads before it exposes crystals.
#[derive(Debug, Clone, Copy)]
pub struct Optics<'a> {
    pub base: &'a Base,
    /// What halation passes twice on its way to the back of the base and up again.
    pub density: f64,
    /// Halation relative to the light from above. `None`: the halo alone, without the light that made it.
    pub halation: Option<f64>,
    /// Scatter in the emulsion: share of contrast left at each of these cycles per mm. May be empty.
    pub cycles: &'a [f64],
    pub mtf: &'a [f64],
    /// Blur by dye clouds that are simulated one by one later, um. It is part of the measured sharpness and must not count twice.
    pub cloud_um: f64,
}

impl Optics<'_> {
    /// Contrast left by scatter, every 1 / `PER_CYCLE` cycles per mm. Beyond the last measurement it keeps falling at the same rate.
    fn scatter(&self, top: f64) -> Vec<f32> {
        let n = self.mtf.len();
        if n < 4 {
            return Vec::new();
        }
        let cloud = |f: f64| (-2.0 * (PI * self.cloud_um * 1e-3 * f).powi(2)).exp();
        let m: Vec<f64> = self.mtf.iter().zip(self.cycles).map(|(m, f)| (m / cloud(*f)).min(1.0)).collect();
        let (f0, f1) = (self.cycles[n - 4], self.cycles[n - 1]);
        let fall = ((m[n - 4].max(1e-6) / m[n - 1].max(1e-6)).ln() / (f1 - f0)).max(1e-3);
        (0..(top * PER_CYCLE) as usize + 3)
            .map(|i| {
                let f = i as f64 / PER_CYCLE;
                let v = if f >= f1 {
                    m[n - 1] * (-fall * (f - f1)).exp()
                } else if f < self.cycles[0] {
                    // Below the first measurement like any smooth blur. A straight line there would veil the whole picture around lamps.
                    1.0 - (1.0 - m[0]) * (f / self.cycles[0]).powi(2)
                } else {
                    let k = self.cycles.partition_point(|c| *c <= f);
                    let (f0, m0) = (self.cycles[k - 1], m[k - 1]);
                    m0 + (m[k] - m0) * (f - f0) / (self.cycles[k] - f0)
                };
                v as f32
            })
            .collect()
    }
}

const PER_CYCLE: f64 = 8.0;

/// The plane `a` after scatter and halation, total light unchanged, edges mirrored. `px`: pixel size in um.
pub fn spread(a: &[f32], w: usize, h: usize, px: f64, o: &Optics) -> Vec<f32> {
    spread_impl(a, w, h, px, o, false).expect("non-compact spread uses infallible allocations")
}

/// Same padded full-plane transforms, with bounded scratch for the kernel transpose.
pub(crate) fn spread_compact(a: &[f32], w: usize, h: usize, px: f64, o: &Optics) -> Result<Vec<f32>, String> {
    spread_impl(a, w, h, px, o, true)
}

fn plane<T: Copy + Default>(w: usize, h: usize, name: &str) -> Result<Vec<T>, String> {
    let len = w.checked_mul(h).ok_or_else(|| format!("{name} dimensions overflow: {w}x{h}"))?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(len).map_err(|err| format!("{name} allocation failed ({w}x{h}): {err}"))?;
    buf.resize(len, T::default());
    Ok(buf)
}

fn spread_impl(a: &[f32], w: usize, h: usize, px: f64, o: &Optics, compact: bool) -> Result<Vec<f32>, String> {
    let reach = 2.0 * o.base.thickness_um;
    let m = ((8.0 * reach / px) as usize).min(2000);
    let (fw, fh) = (smooth(w + 2 * m), smooth(h + 2 * m));
    let signed = |i: usize, n: usize| if 2 * i > n { i as f64 - n as f64 } else { i as f64 };

    let mut f = if compact { plane(fw, fh, "FFT input")? } else { vec![Complex::<f32>::default(); fw * fh] };
    f.par_chunks_mut(fw).enumerate().for_each(|(y, row)| {
        let from = mirror(y as isize - m as isize, h) * w;
        for (x, v) in row.iter_mut().enumerate() {
            v.re = a[from + mirror(x as isize - m as isize, w)];
        }
    });
    let mut f = forward(f, fw, fh, compact)?;

    if o.halation.is_none_or(|q| q > 0.0) {
        let scale = (px / reach).powi(2);
        let kernel = |y, row: &mut [Complex<f32>]| {
            let dy = signed(y, fh);
            for (x, v) in row.iter_mut().enumerate() {
                let dx = signed(x, fw);
                let mut sum = 0.0;
                for i in 0..9 {
                    let (oy, ox) = ((i / 3) as f64 - 1.0, (i % 3) as f64 - 1.0);
                    let t2 = ((dy + oy / 3.0).powi(2) + (dx + ox / 3.0).powi(2)) * scale;
                    sum += back(t2.sqrt(), o.base, o.density) / (1.0 + t2).powi(2);
                }
                *v = Complex::new((sum * scale / (9.0 * PI)) as f32, 0.0);
            }
        };
        let k = if compact {
            forward_rows(fw, fh, kernel)?
        } else {
            let mut k = vec![Complex::default(); fw * fh];
            k.par_chunks_mut(fw).enumerate().for_each(|(y, row)| kernel(y, row));
            forward(k, fw, fh, false)?
        };
        let one = Complex::new(1.0f32, 0.0);
        let bounced = |v: Complex<f32>| v / (one - v * EMULSION);
        let total = bounced(k[0]).re;
        f.par_iter_mut().zip(&k).for_each(|(f, k)| {
            let halo = bounced(*k) / total;
            // Dividing by 1 + q keeps uniform areas unchanged: the published curves already contain halation.
            *f = *f * o.halation.map_or(halo, |q| (one + halo * q as f32) / (1.0 + q as f32));
        });
    }
    let per = |n: usize| 1000.0 / (n as f64 * px);
    let scatter = o.scatter((per(fw) * fw as f64 / 2.0).hypot(per(fh) * fh as f64 / 2.0));
    if !scatter.is_empty() {
        // On its side: each row is one horizontal frequency.
        f.par_chunks_mut(fh).enumerate().for_each(|(x, col)| {
            let fx = signed(x, fw) * per(fw);
            for (y, v) in col.iter_mut().enumerate() {
                let t = fx.hypot(signed(y, fh) * per(fh)) * PER_CYCLE;
                let (i, t) = (t as usize, t.fract() as f32);
                *v = *v * (scatter[i] + (scatter[i + 1] - scatter[i]) * t);
            }
        });
    }

    rows(&mut f, fh, true);
    f = transpose_fft(&f, fh, fw, compact)?;
    rows(&mut f, fw, true);
    let total = 1.0 / (fw * fh) as f32;
    let mut out = if compact { plane(w, h, "FFT output")? } else { vec![0f32; w * h] };
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let from = (y + m) * fw + m;
        for (v, c) in row.iter_mut().zip(&f[from..from + w]) {
            *v = (c.re * total).max(0.0);
        }
    });
    Ok(out)
}

fn transpose_fft(a: &[Complex<f32>], w: usize, h: usize, compact: bool) -> Result<Vec<Complex<f32>>, String> {
    if !compact {
        return Ok(transpose(a, w, h));
    }
    // Keep the 16-column blocks of blur::transpose, which allocates its own destination.
    const BLOCK: usize = 16;
    let mut out = plane(h, w, "FFT transpose")?;
    out.par_chunks_mut(h * BLOCK).enumerate().for_each(|(block, dst)| {
        let x = block * BLOCK;
        let cols = dst.len() / h;
        for (y, row) in a.chunks_exact(w).enumerate() {
            for (k, &v) in row[x..x + cols].iter().enumerate() {
                dst[k * h + y] = v;
            }
        }
    });
    Ok(out)
}

/// Two-dimensional transform; the result lies on its side.
fn forward(mut a: Vec<Complex<f32>>, w: usize, h: usize, compact: bool) -> Result<Vec<Complex<f32>>, String> {
    rows(&mut a, w, false);
    let mut t = transpose_fft(&a, w, h, compact)?;
    drop(a);
    rows(&mut t, h, false);
    Ok(t)
}

// While the image spectrum is live, avoid holding both a kernel and its
// transpose. Transform complete rows in the same groups of four as forward(),
// transpose into their final locations, then transform complete columns.
fn forward_rows(w: usize, h: usize, fill: impl Fn(usize, &mut [Complex<f32>]) + Sync) -> Result<Vec<Complex<f32>>, String> {
    const BAND: usize = 32;
    let fft = FftPlanner::new().plan_fft_forward(w);
    let mut t = plane(w, h, "FFT kernel")?;
    let mut scratch = plane(w, BAND.min(h), "FFT kernel scratch")?;
    for y in (0..h).step_by(BAND) {
        let n = BAND.min(h - y);
        let band = &mut scratch[..n * w];
        band.par_chunks_mut(w * 4).enumerate().for_each(|(block, group)| {
            for (i, row) in group.chunks_mut(w).enumerate() {
                fill(y + block * 4 + i, row);
            }
            fft.process(group);
        });
        t.par_chunks_mut(h).enumerate().for_each(|(x, col)| {
            for (dst, row) in col[y..y + n].iter_mut().zip(band.chunks_exact(w)) {
                *dst = row[x];
            }
        });
    }
    rows(&mut t, h, false);
    Ok(t)
}

fn rows(a: &mut [Complex<f32>], n: usize, inverse: bool) {
    let mut planner = FftPlanner::<f32>::new();
    let fft = if inverse { planner.plan_fft_inverse(n) } else { planner.plan_fft_forward(n) };
    a.par_chunks_mut(n * 4).for_each(|r| fft.process(r));
}

/// The next size the transform handles fast: only factors 2, 3 and 5.
fn smooth(n: usize) -> usize {
    let mut n = n.max(1);
    loop {
        let mut k = n;
        for p in [2, 3, 5] {
            while k % p == 0 {
                k /= p;
            }
        }
        if k == 1 {
            return n;
        }
        n += 1;
    }
}
