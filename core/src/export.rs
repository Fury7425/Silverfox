//! JPEG and 16-bit TIFF files with the colour profile embedded.

use crate::{
    bake::{Space, decode},
    render::Frame,
    spectra::{W65, adapt, mul, rgb_to_xyz},
};
use rayon::prelude::*;
use std::{fs, path::Path};

/// Write by extension: .tif/.tiff is 16-bit TIFF, anything else JPEG.
pub fn save(path: &Path, f: &Frame, space: Space, quality: u8) -> Result<(), String> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let bytes = if ext == "tif" || ext == "tiff" { tiff16(f, space)? } else { jpeg(f, space, quality)? };
    // Write beside the target first, so a failed export never leaves a broken file under the real name.
    let part = path.with_extension(format!("{ext}.part"));
    fs::write(&part, bytes).and_then(|_| fs::rename(&part, path)).map_err(|e| {
        let _ = fs::remove_file(&part);
        e.to_string()
    })
}

pub fn rgb8(f: &Frame) -> Vec<u8> {
    f.rgb.par_iter().flat_map_iter(|c| c.map(|v| (v * 255.0 + 0.5) as u8)).collect()
}

/// Opaque BGRA, the order the UI toolkit wants.
pub fn bgra8(f: &Frame) -> Vec<u8> {
    let b = |v: f32| (v * 255.0 + 0.5) as u8;
    f.rgb.par_iter().flat_map_iter(|c| [b(c[2]), b(c[1]), b(c[0]), 255]).collect()
}

pub fn jpeg(f: &Frame, space: Space, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode(&rgb8(f), f.w as u32, f.h as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    // The colour profile goes in an APP2 segment right after the start marker.
    let mut body = b"ICC_PROFILE\0\x01\x01".to_vec();
    body.extend(icc(space));
    let mut seg = vec![0xFF, 0xE2];
    seg.extend(((body.len() + 2) as u16).to_be_bytes());
    seg.extend(body);
    out.splice(2..2, seg);
    Ok(out)
}

pub fn tiff16(f: &Frame, space: Space) -> Result<Vec<u8>, String> {
    let size = u32::try_from(f.rgb.len() * 6).map_err(|_| "picture too large for TIFF")?;
    let icc = icc(space);
    const ENTRIES: u32 = 14;
    let extra = 8 + 2 + ENTRIES * 12 + 4; // header and directory
    let (bits, res, prof) = (extra, extra + 6, extra + 14);
    let data = (prof + icc.len() as u32).next_multiple_of(2);
    let mut o = b"II*\0\x08\0\0\0".to_vec();
    o.extend((ENTRIES as u16).to_le_bytes());
    let mut tag = |id: u16, kind: u16, count: u32, value: u32| {
        o.extend(id.to_le_bytes());
        o.extend(kind.to_le_bytes());
        o.extend(count.to_le_bytes());
        o.extend(value.to_le_bytes());
    };
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    tag(256, LONG, 1, f.w as u32);
    tag(257, LONG, 1, f.h as u32);
    tag(258, SHORT, 3, bits);
    tag(259, SHORT, 1, 1); // uncompressed
    tag(262, SHORT, 1, 2); // RGB
    tag(273, LONG, 1, data);
    tag(277, SHORT, 1, 3);
    tag(278, LONG, 1, f.h as u32);
    tag(279, LONG, 1, size);
    tag(282, 5, 1, res);
    tag(283, 5, 1, res);
    tag(284, SHORT, 1, 1);
    tag(296, SHORT, 1, 2);
    tag(34675, 7, icc.len() as u32, prof);
    o.extend([0; 4]); // no further directory
    for _ in 0..3 {
        o.extend(16u16.to_le_bytes());
    }
    o.extend(300u32.to_le_bytes());
    o.extend(1u32.to_le_bytes());
    o.extend(&icc);
    o.resize(data as usize, 0);
    o.par_extend(f.rgb.par_iter().flat_map_iter(|c| c.map(|v| ((v * 65535.0 + 0.5) as u16).to_le_bytes()).into_iter().flatten()));
    Ok(o)
}

/// A small matrix/curve ICC v2 profile for the output space.
pub fn icc(space: Space) -> Vec<u8> {
    let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let xyz = |c: [f64; 3]| -> Vec<u8> {
        let mut o = b"XYZ \0\0\0\0".to_vec();
        c.iter().for_each(|v| o.extend(fixed(*v)));
        o
    };
    let pcs = [0.9642, 1.0, 0.8249];
    let m = mul(&adapt(W65, pcs), &rgb_to_xyz(space.primaries()));
    let name = match space {
        Space::Srgb => "sRGB (Silverfox)",
        Space::DisplayP3 => "Display P3 (Silverfox)",
    };
    let mut desc = b"desc\0\0\0\0".to_vec();
    desc.extend((name.len() as u32 + 1).to_be_bytes());
    desc.extend(name.bytes());
    desc.extend([0; 1 + 4 + 4 + 2 + 1 + 67]);
    let mut curve = b"curv\0\0\0\0".to_vec();
    curve.extend(1024u32.to_be_bytes());
    (0..1024).for_each(|i| curve.extend(((decode(i as f64 / 1023.0) * 65535.0).round() as u16).to_be_bytes()));
    let col = |k: usize| xyz([m[0][k], m[1][k], m[2][k]]);
    let blocks: [(&[u8; 4], Vec<u8>); 7] = [
        (b"desc", desc),
        (b"cprt", b"text\0\0\0\0No copyright, use freely\0".to_vec()),
        (b"wtpt", xyz(pcs)),
        (b"rXYZ", col(0)),
        (b"gXYZ", col(1)),
        (b"bXYZ", col(2)),
        (b"rTRC", curve),
    ];
    let count = blocks.len() + 2; // green and blue share the red curve
    let mut table = (count as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    let base = 128 + 4 + 12 * count;
    let mut place = (0, 0);
    for (sig, body) in &blocks {
        place = (base + data.len(), body.len());
        table.extend(*sig);
        table.extend((place.0 as u32).to_be_bytes());
        table.extend((place.1 as u32).to_be_bytes());
        data.extend(body);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    for sig in [b"gTRC", b"bTRC"] {
        table.extend(sig);
        table.extend((place.0 as u32).to_be_bytes());
        table.extend((place.1 as u32).to_be_bytes());
    }
    let mut o = vec![0u8; 128];
    o[0..4].copy_from_slice(&((base + data.len()) as u32).to_be_bytes());
    o[8..12].copy_from_slice(&[2, 0x40, 0, 0]);
    o[12..24].copy_from_slice(b"mntrRGB XYZ ");
    o[24..36].copy_from_slice(&[0x07, 0xEA, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    o[36..40].copy_from_slice(b"acsp");
    for (i, v) in pcs.iter().enumerate() {
        o[68 + 4 * i..72 + 4 * i].copy_from_slice(&fixed(*v));
    }
    o.extend(table);
    o.extend(data);
    o
}
