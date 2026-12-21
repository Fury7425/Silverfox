//! Mobile allowlist for classic little-endian TIFF. Check the complete directory
//! graph and raster before handing the same immutable buffer to a specific decoder.
use crate::protocol::{EngineError, ErrorCode};
use rawler::{
    decoders::{Decoder, RawDecodeParams, arw::ArwDecoder, dng::DngDecoder},
    formats::tiff::GenericTiffReader,
    rawsource::RawSource,
};
use silverfox_core::{Photo, photo::develop_sensor};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub const MAX_BYTES: u64 = 96 * 1024 * 1024;
const MAX_METADATA: usize = 4 * 1024 * 1024;
const MAX_IFDS: usize = 16;
const MAX_STRIPS: usize = 4096;

type Result<T> = std::result::Result<T, EngineError>;
fn invalid() -> EngineError {
    EngineError::new(
        ErrorCode::Input,
        "Invalid or unsupported RAW. Use uncompressed Bayer DNG or compressed Sony ILCE-7M3 ARW.",
    )
}
fn require(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid()) }
}

pub fn is_tiff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*")
}

fn word(data: &[u8], pos: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(
        data.get(pos..pos + 2)
            .ok_or_else(invalid)?
            .try_into()
            .unwrap(),
    ) as usize)
}
fn long(data: &[u8], pos: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(
        data.get(pos..pos + 4)
            .ok_or_else(invalid)?
            .try_into()
            .unwrap(),
    ) as usize)
}

#[derive(Clone, Copy)]
struct Field<'a> {
    kind: usize,
    count: usize,
    offset: usize,
    data: &'a [u8],
}
impl Field<'_> {
    fn number(self, index: usize) -> Result<usize> {
        match self.kind {
            3 => word(self.data, 2 * index),
            4 => long(self.data, 4 * index),
            _ => Err(invalid()),
        }
    }
}
struct Directory<'a>(BTreeMap<usize, Field<'a>>);
impl<'a> Directory<'a> {
    fn has(&self, tag: usize) -> bool {
        self.0.contains_key(&tag)
    }
    fn field(&self, tag: usize) -> Result<Field<'a>> {
        self.0.get(&tag).copied().ok_or_else(invalid)
    }
    fn values<const N: usize>(&self, tag: usize) -> Result<[usize; N]> {
        let f = self.field(tag)?;
        require(f.count == N)?;
        let mut v = [0; N];
        for (i, n) in v.iter_mut().enumerate() {
            *n = f.number(i)?;
        }
        Ok(v)
    }
    fn one(&self, tag: usize) -> Result<usize> {
        Ok(self.values::<1>(tag)?[0])
    }
    fn optional(&self, tag: usize, default: usize) -> Result<usize> {
        if self.has(tag) {
            self.one(tag)
        } else {
            Ok(default)
        }
    }
}

// All offsets/counts are u32 or smaller on the supported 64-bit targets.
// Charge even aliased values separately, as rawler allocates a copy per entry.
fn directory<'a>(
    bytes: &'a [u8],
    pos: usize,
    base: usize,
    budget: &mut usize,
) -> Result<(Directory<'a>, usize)> {
    let n = word(bytes, pos)?;
    require((1..=512).contains(&n))?;
    let next = long(bytes, pos + 2 + 12 * n)?;
    let mut fields = BTreeMap::new();
    for i in 0..n {
        let p = pos + 2 + 12 * i;
        let tag = word(bytes, p)?;
        let kind = word(bytes, p + 2)?;
        let count = long(bytes, p + 4)?;
        let unit = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return Err(invalid()),
        };
        let size = count.checked_mul(unit).ok_or_else(invalid)?;
        *budget = budget.checked_sub(size).ok_or_else(invalid)?;
        let offset = if size <= 4 {
            p + 8
        } else {
            long(bytes, p + 8)?.checked_sub(base).ok_or_else(invalid)?
        };
        let data = bytes.get(offset..offset + size).ok_or_else(invalid)?;
        require(
            fields
                .insert(
                    tag,
                    Field {
                        kind,
                        count,
                        offset,
                        data,
                    },
                )
                .is_none(),
        )?;
    }
    Ok((Directory(fields), next))
}

pub struct Sensor {
    pub width: usize,
    pub height: usize,
    pub orientation: usize,
    pub format: &'static str,
    raster: (usize, usize),
    crop: [usize; 4],
}

pub fn inspect(bytes: &[u8]) -> Result<Sensor> {
    require(bytes.starts_with(b"II*\0") && bytes.len() as u64 <= MAX_BYTES)?;
    let root_pos = long(bytes, 4)?;
    let mut pending = vec![root_pos];
    let mut seen = BTreeSet::new();
    let mut budget = MAX_METADATA;
    let mut dirs = BTreeMap::new();
    let mut previews = Vec::new();
    while let Some(pos) = pending.pop() {
        require(pos >= 8 && seen.insert(pos) && seen.len() <= MAX_IFDS)?;
        let (dir, next) = directory(bytes, pos, 0, &mut budget)?;
        if next != 0 {
            pending.push(next);
        }
        for tag in [330, 34665, 34853, 40965] {
            if let Some(field) = dir.0.get(&tag) {
                require(field.kind == 4 && (1..=MAX_IFDS).contains(&field.count))?;
                for i in 0..field.count {
                    pending.push(field.number(i)?);
                }
            }
        }
        // rawler 0.8 also treats ICCProfile as an IFD pointer.
        require(!dir.has(34675) && pending.len() + seen.len() <= MAX_IFDS)?;
        if dir.has(513) || dir.has(514) {
            let (start, len) = (dir.one(513)?, dir.one(514)?);
            require(start >= 8 && len > 0 && start + len <= bytes.len())?;
            previews.push(start..start + len);
        }
        dirs.insert(pos, dir);
    }
    let root = &dirs[&root_pos];
    let dng = root.has(50706);
    let orientation = root.optional(274, 1)?;
    require((1..=8).contains(&orientation))?;
    // Disallow ambiguous decoder selection. Only IFD0 or a direct SubIFD
    // may describe the full CFA image. No auxiliary full-resolution pages.
    let mut candidates = dirs
        .iter()
        .filter(|(_, d)| d.has(262) && d.one(262).ok() == Some(32803));
    let (&pos, raw) = candidates.next().ok_or_else(invalid)?;
    require(candidates.next().is_none() && (pos == root_pos || root.one(330)? == pos))?;
    for (&p, d) in &dirs {
        if p != pos {
            require(!d.has(273) && (!d.has(259) || d.optional(254, 0)? & 1 == 1))?;
        }
        require(!d.has(324) && !d.has(325))?;
    }
    let (w, h) = (raw.one(256)?, raw.one(257)?);
    if !(16..=16384).contains(&w) || !(16..=16384).contains(&h) || w * h > 32_000_000 {
        return Err(EngineError::new(
            ErrorCode::Limit,
            "RAW raster must be 16–16384 px per axis, up to 32 MP",
        ));
    }
    require(w % 2 == 0 && h % 2 == 0)?;
    require(raw.optional(274, orientation)? == orientation)?;
    require(raw.optional(254, 0)? == 0 && raw.one(277)? == 1 && raw.values(33421)? == [2, 2])?;
    for tag in [266, 284, 317, 339, 50711, 50975, 52547] {
        require(raw.optional(tag, 1)? == 1)?;
    }
    let pattern = raw.field(33422)?;
    require(
        pattern.kind == 1
            && matches!(
                pattern.data,
                [0, 1, 1, 2] | [2, 1, 1, 0] | [1, 0, 2, 1] | [1, 2, 0, 1]
            ),
    )?;
    let bits = raw.one(258)?;
    let row_bytes = if dng {
        let version = root.field(50706)?;
        require(version.kind == 1 && matches!(version.data, [1, 0..=7, _, _]))?;
        require(
            raw.one(259)? == 1 && matches!(bits, 12 | 16) && w * bits % 8 == 0 && !raw.has(50712),
        )?;
        for directory in [root, raw] {
            if directory.has(50710) {
                let planes = directory.field(50710)?;
                require(planes.kind == 1 && planes.data == [0, 1, 2])?;
            }
            require(![50715, 50716, 50974].iter().any(|&tag| directory.has(tag)))?;
        }
        require(root.has(50721) || root.has(50722))?;
        for tag in [50721, 50722] {
            if let Some(f) = root.0.get(&tag) {
                require(f.kind == 10 && f.count == 9)?;
                for i in 0..9 {
                    require(long(f.data, i * 8 + 4)? != 0)?;
                }
            }
        }
        let repeat = if raw.has(50713) {
            raw.values(50713)?
        } else {
            [1, 1]
        };
        require(matches!(repeat, [1, 1] | [2, 2]))?;
        let white = raw.optional(50717, (1 << bits) - 1)?;
        require((1..(1 << bits)).contains(&white))?;
        if raw.has(50714) {
            let black = raw.field(50714)?;
            require(black.count == repeat[0] * repeat[1])?;
            for i in 0..black.count {
                if black.kind == 5 {
                    let denominator = long(black.data, 8 * i + 4)?;
                    require(denominator > 0 && long(black.data, 8 * i)? < white * denominator)?;
                } else {
                    require(black.number(i)? < white)?;
                }
            }
        }
        w * bits / 8
    } else {
        require(
            root.field(271)?.kind == 2
                && root.field(272)?.kind == 2
                && root.field(271)?.data == b"SONY\0"
                && root.field(272)?.data == b"ILCE-7M3\0"
                && (w, h) == (6048, 4024)
                && raw.one(259)? == 32767
                && bits == 14
                && pattern.data == [0, 1, 1, 2]
                && raw.field(0x7010)?.kind == 3
                && raw.field(0x7010)?.count == 4
                && !raw.has(0x7038)
                && !raw.has(50829)
                && raw.has(50719),
        )?;
        check_sony(bytes, root, &dirs, &mut budget)?;
        w // ARW2 compressed storage is one byte per sensor site.
    };
    let rows = raw.optional(278, h)?;
    let offsets = raw.field(273)?;
    let sizes = raw.field(279)?;
    require(
        rows > 0
            && rows <= h
            && offsets.kind == 4
            && sizes.kind == 4
            && offsets.count == h.div_ceil(rows)
            && offsets.count == sizes.count
            && offsets.count <= MAX_STRIPS
            && (dng || offsets.count == 1),
    )?;
    let mut end = 8;
    for i in 0..offsets.count {
        let (start, len) = (offsets.number(i)?, sizes.number(i)?);
        require(
            start >= end && len == row_bytes * rows.min(h - i * rows) && start + len <= bytes.len(),
        )?;
        end = start + len;
        require(previews.iter().all(|p| p.end <= start || p.start >= end))?;
        for (&addr, d) in &dirs {
            require(addr + 6 + 12 * d.0.len() <= start || addr >= end)?;
            require(
                d.0.values()
                    .all(|v| v.offset + v.data.len() <= start || v.offset >= end),
            )?;
        }
    }
    let [top, left, bottom, right] = if raw.has(50829) {
        raw.values(50829)?
    } else {
        [0, 0, h, w]
    };
    require(left + 16 <= right && top + 16 <= bottom && right <= w && bottom <= h)?;
    require(left % 2 == 0 && top % 2 == 0)?;
    let ([x, y], [width, height]) = if raw.has(50719) || raw.has(50720) {
        (raw.values(50719)?, raw.values(50720)?)
    } else {
        ([0, 0], [right - left, bottom - top])
    };
    require(width >= 2 && height >= 2 && left + x + width <= right && top + y + height <= bottom)?;
    Ok(Sensor {
        width,
        height,
        orientation,
        format: if dng { "DNG" } else { "ARW" },
        raster: (w, h),
        crop: [left + x, top + y, left + x + width, top + y + height],
    })
}

fn check_sony(
    bytes: &[u8],
    root: &Directory,
    dirs: &BTreeMap<usize, Directory>,
    budget: &mut usize,
) -> Result<()> {
    let exif = dirs.get(&root.one(34665)?).ok_or_else(invalid)?;
    let maker = exif.field(37500)?;
    require(
        dirs.values().filter(|d| d.has(37500)).count() == 1 && maker.kind == 7 && maker.count >= 12,
    )?;
    // This camera writes a bare little-endian MakerNote directory.
    require(word(maker.data, 0)? <= 512)?;
    directory(bytes, maker.offset, 0, budget)?;
    let private = root.field(50740)?;
    require(private.kind == 1 && private.count == 4)?;
    let (sr2, _) = directory(bytes, long(private.data, 0)?, 0, budget)?;
    let (start, len) = (sr2.one(0x7200)?, sr2.one(0x7201)?);
    let key = sr2.field(0x7221)?;
    require(
        key.kind == 7
            && key.count == 4
            && (8..=256 * 1024).contains(&len)
            && start + len <= bytes.len(),
    )?;
    let metadata = sony_metadata(&bytes[start..start + len], long(key.data, 0)? as u32);
    let (calibration, _) = directory(&metadata, 0, start, budget)?;
    let balance = if calibration.has(0x7303) {
        0x7303
    } else {
        0x7313
    };
    require(calibration.field(balance)?.count == 4)?;
    Ok(())
}

// SR2 calibration data contains one more TIFF directory. Read the standard
// Sony word stream as in rawler 0.8 arw.rs so its allocation counts are also
// checked before raw_image. rawler handles the actual calibration and pixels.
fn sony_metadata(data: &[u8], mut seed: u32) -> Vec<u8> {
    let mut pad = [0u32; 128];
    for value in &mut pad[..4] {
        seed = seed.wrapping_mul(48828125).wrapping_add(1);
        *value = seed;
    }
    pad[3] = (pad[3] << 1) | ((pad[0] ^ pad[2]) >> 31);
    for i in 4..127 {
        pad[i] = ((pad[i - 4] ^ pad[i - 2]) << 1) | ((pad[i - 3] ^ pad[i - 1]) >> 31);
    }
    let mut out = Vec::with_capacity(data.len());
    for (i, word) in data.chunks_exact(4).enumerate() {
        let mask = pad[i % 128] ^ pad[(i + 64) % 128];
        pad[(i + 127) % 128] = mask;
        out.extend_from_slice(&(u32::from_be_bytes(word.try_into().unwrap()) ^ mask).to_be_bytes());
    }
    out
}

impl Sensor {
    pub fn raster_long_edge(&self) -> usize {
        self.raster.0.max(self.raster.1)
    }

    pub fn decode(&self, bytes: Vec<u8>, factor: usize) -> Result<Photo> {
        std::panic::catch_unwind(|| {
            let src = RawSource::new_from_shared_vec(Arc::new(bytes));
            let tiff = GenericTiffReader::new(&mut src.reader(), 0, 0, Some(MAX_IFDS), &[])
                .map_err(|_| invalid())?;
            let loader = rawler::global_loader();
            let decoder: Box<dyn Decoder> = if self.format == "DNG" {
                Box::new(DngDecoder::new(&src, tiff, loader).map_err(|_| invalid())?)
            } else {
                Box::new(ArwDecoder::new(&src, tiff, loader).map_err(|_| invalid())?)
            };
            let raw = decoder
                .raw_image(&src, &RawDecodeParams::default(), false)
                .map_err(|_| invalid())?;
            drop(decoder);
            drop(src);
            let crop = raw
                .crop_area
                .or(raw.active_area)
                .map_or([0, 0, raw.width, raw.height], |r| r.as_ltrb());
            require((raw.width, raw.height) == self.raster && raw.cpp == 1 && crop == self.crop)?;
            let black = raw.blacklevel.as_bayer_array();
            let white = raw.whitelevel.as_bayer_array();
            require((0..4).all(|i| black[i] >= 0.0 && black[i] < white[i]))?;
            let turn = rawler::Orientation::from_u16(self.orientation as u16);
            let photo = develop_sensor(raw, turn, factor).map_err(|_| invalid())?;
            let (w, h) = (self.width.div_ceil(factor), self.height.div_ceil(factor));
            require(
                (photo.w, photo.h)
                    == if self.orientation >= 5 {
                        (h, w)
                    } else {
                        (w, h)
                    },
            )?;
            Ok(photo)
        })
        .unwrap_or_else(|_| Err(invalid()))
    }
}
