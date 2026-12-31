//! Reading ibisPaint brushes shared as QR code images.
//!
//! Each QR payload starts with `IPBZ`, a big-endian `u32` app version (`140100` for 14.1.0), and
//! raw DEFLATE-compressed chunk data containing brush fields in big-endian order. Pictures used by
//! the brush (pattern and texture) are stored only as MD5 digests, not embedded pixels.

use crate::geom::Vec2;

/// Brush settings decoded from an ibisPaint `IPBZ` QR payload.
#[derive(Clone, Debug, PartialEq)]
pub struct IbisBrush {
    pub app_version: u32,
    pub kind: IbisKind,
    pub id: u32,
    pub base: u32,
    pub name: String,
    pub thickness: f32,
    pub min_thickness: f32,
    pub max_thickness: f32,
    pub opacity: f32,
    pub start_thickness: f32,
    pub end_thickness: f32,
    pub start_opacity: f32,
    pub end_opacity: f32,
    pub angle: f32,
    pub spacing: f32,
    pub pattern_opacity: f32,
    pub switches: u32,
    pub pressure_thickness: f32,
    pub pressure_opacity: f32,
    pub speed_thickness: f32,
    pub speed_opacity: f32,
    pub speed_blur: f32,
    pub jitter: [f32; 5],
    pub colour_jitter: [f32; 3],
    pub particles: [f32; 3],
    pub water: [f32; 3],
    pub blend: u16,
    pub colour: [u8; 4],
    pub pattern: Option<[u8; 16]>,
    pub texture: Option<[u8; 16]>,
    pub third_picture: Option<[u8; 16]>,
    pub texture_scale: f32,
    pub texture_angle: f32,
    pub curves: Vec<Vec<Vec2>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IbisKind {
    Mono,
    Water,
    Double,
    Colour,
    Other(u16),
}

const MAGIC: &[u8; 4] = b"IPBZ";
const BRUSH_CHUNK: u32 = 0x0100_0202;
const MOST_UNPACKED: usize = 64 << 10;
const NO_PICTURE: [u8; 16] =
    [0xa5, 0x4f, 0x00, 0x41, 0xa9, 0xe1, 0x5b, 0x05, 0x0f, 0x25, 0xc4, 0x63, 0xf1, 0xdb, 0x74, 0x49];
const MOST_POINTS: u32 = 256;

const MOST_PIXELS: usize = 4 << 20;
const MOST_DOUBLED: usize = 5 << 18;
const LEAST_HALVED: usize = 600;

/// Decode a raw `IPBZ` QR payload into an [`IbisBrush`].
pub fn read_code(bytes: &[u8]) -> Option<IbisBrush> {
    let rest = bytes.strip_prefix(MAGIC)?;
    let (version, packed) = rest.split_first_chunk::<4>()?;
    let unpacked = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, MOST_UNPACKED).ok()?;
    let mut chunk = Reader(&unpacked);
    if chunk.u32()? != BRUSH_CHUNK {
        return None;
    }
    let length = chunk.u32()?;
    let body = chunk.bytes(length as usize)?;
    if i64::from(chunk.i32()?) != -(i64::from(length) + 8) {
        return None;
    }
    parse_brush(u32::from_be_bytes(*version), body)
}

/// Detect and decode ibisPaint brush QR codes from an 8-bit grayscale image (`0` black, `255` white).
/// Checks both dark-on-light and light-on-dark polarities and returns unique brushes in row order.
pub fn read_picture(width: usize, height: usize, grey: &[u8]) -> Vec<IbisBrush> {
    if width == 0 || height == 0 || width.checked_mul(height).is_none_or(|n| grey.len() < n) {
        return Vec::new();
    }
    let (mut w, mut h, mut pixels) = (width, height, grey.get(..width * height).unwrap_or_default().to_vec());
    let mut unit = 1.0f32;
    while w.saturating_mul(h) > MOST_PIXELS {
        (w, h, pixels) = halved(w, h, &pixels);
        unit *= 2.0;
    }
    let mut found: Vec<crate::qr::DecodedQr> = Vec::new();
    for light_on_dark in [false, true] {
        let seen = if light_on_dark { pixels.iter().map(|v| 255 - v).collect() } else { pixels.clone() };
        join(&mut found, crate::qr::decode_grey(w, h, &seen), unit);
        if w * h <= MOST_DOUBLED {
            let (dw, dh, up) = doubled(w, h, &seen);
            join(&mut found, crate::qr::decode_grey(dw, dh, &up), unit * 0.5);
        }
        if w.min(h) >= LEAST_HALVED {
            let (hw, hh, down) = halved(w, h, &seen);
            join(&mut found, crate::qr::decode_grey(hw, hh, &down), unit * 2.0);
        }
    }
    found.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<Vec<crate::qr::DecodedQr>> = Vec::new();
    for code in found {
        match rows.last_mut() {
            Some(row) if row.first().is_some_and(|f| code.y - f.y < f.side.max(code.side) * 0.5) => row.push(code),
            _ => rows.push(vec![code]),
        }
    }
    rows.into_iter()
        .flat_map(|mut row| {
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
            row
        })
        .filter_map(|code| read_code(&code.bytes))
        .collect()
}

fn join(found: &mut Vec<crate::qr::DecodedQr>, read: Vec<crate::qr::DecodedQr>, unit: f32) {
    for mut code in read {
        code.x *= unit;
        code.y *= unit;
        code.side *= unit;
        let dup = found.iter().any(|existing| {
            let reach = existing.side.max(code.side) * 0.5;
            existing.bytes == code.bytes && (existing.x - code.x).hypot(existing.y - code.y) < reach
        });
        if !dup {
            found.push(code);
        }
    }
}

fn doubled(w: usize, h: usize, grey: &[u8]) -> (usize, usize, Vec<u8>) {
    let (dw, dh) = (w * 2, h * 2);
    let mut out = vec![255u8; dw * dh];
    for y in 0..h {
        for x in 0..w {
            let v = grey.get(y * w + x).copied().unwrap_or(255);
            for dy in 0..2 {
                for dx in 0..2 {
                    if let Some(slot) = out.get_mut((y * 2 + dy) * dw + x * 2 + dx) {
                        *slot = v;
                    }
                }
            }
        }
    }
    (dw, dh, out)
}

fn halved(w: usize, h: usize, grey: &[u8]) -> (usize, usize, Vec<u8>) {
    let (hw, hh) = (w / 2, h / 2);
    let mut out = vec![255u8; hw * hh];
    for y in 0..hh {
        for x in 0..hw {
            let mut sum = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    sum += u32::from(grey.get((y * 2 + dy) * w + x * 2 + dx).copied().unwrap_or(255));
                }
            }
            if let Some(slot) = out.get_mut(y * hw + x) {
                *slot = ((sum + 2) / 4) as u8;
            }
        }
    }
    (hw, hh, out)
}

fn parse_brush(app_version: u32, body: &[u8]) -> Option<IbisBrush> {
    let mut r = Reader(body);
    r.u16()?;
    let kind = match r.u16()? {
        0 => IbisKind::Mono,
        1 => IbisKind::Water,
        2 => IbisKind::Double,
        3 => IbisKind::Colour,
        n => IbisKind::Other(n),
    };
    let id = r.u32()?;
    let base = r.u32()?;
    let [thickness, max_thickness, start_thickness, end_thickness, start_opacity, end_opacity, angle, spacing, opacity] =
        r.f32s::<9>()?;
    let switches = r.u32()?;
    let n = r.f32s::<24>()?;
    let at = |i: usize| n.get(i).copied().unwrap_or(0.0);
    let pattern = r.digest()?;
    let texture = r.digest()?;
    let name = r.text()?;
    let blend = r.u16()?;
    let colour = r.u32()?.to_be_bytes();
    let [_, particle_size, particle_count, particle_lean] = r.f32s::<4>()?;
    let colour_jitter = r.f32s::<3>()?;
    let third_picture = r.digest()?;
    r.f32s::<8>()?;
    let _ = r.bytes(16);
    let mut curves = Vec::new();
    for _ in 0..2 {
        match r.curve() {
            Some(c) => curves.push(c),
            None => break,
        }
    }
    Some(IbisBrush {
        app_version,
        kind,
        id,
        base,
        name,
        thickness,
        min_thickness: at(23),
        max_thickness,
        opacity,
        start_thickness,
        end_thickness,
        start_opacity,
        end_opacity,
        angle,
        spacing,
        pattern_opacity: at(6),
        switches,
        pressure_thickness: at(1),
        pressure_opacity: at(0),
        speed_thickness: at(15),
        speed_opacity: at(16),
        speed_blur: at(17),
        jitter: [at(7), at(8), at(9), at(10), at(11)],
        colour_jitter,
        particles: [particle_size, particle_count, particle_lean],
        water: [at(12), at(13), at(14)],
        blend,
        colour,
        pattern,
        texture,
        third_picture,
        texture_scale: at(19),
        texture_angle: at(20),
        curves,
    })
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_be_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_be_bytes)
    }

    fn i32(&mut self) -> Option<i32> {
        self.array().map(i32::from_be_bytes)
    }

    fn f32s<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            let f = f32::from_be_bytes(self.array()?);
            *v = if f.is_finite() { f } else { 0.0 };
        }
        Some(out)
    }

    fn digest(&mut self) -> Option<Option<[u8; 16]>> {
        if self.u32()? != 16 {
            return None;
        }
        let d = self.array::<16>()?;
        Some((d != NO_PICTURE).then_some(d))
    }

    fn text(&mut self) -> Option<String> {
        let n = self.u16()?;
        let bytes = self.bytes(usize::from(n))?.to_vec();
        if n > 0 && self.u16()? != 0 {
            return None;
        }
        Some(modified_utf8(&bytes))
    }

    fn curve(&mut self) -> Option<Vec<Vec2>> {
        let n = self.u32()?;
        if n == 0 || n > MOST_POINTS {
            return None;
        }
        let mut points = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let [x, y] = self.f32s::<2>()?;
            points.push(Vec2::new(x.clamp(0.0, 1.0), (1.0 - y).clamp(0.0, 1.0)));
        }
        Some(points)
    }
}

fn modified_utf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&b, tail)) = rest.split_first() {
        let (unit, used) = match b {
            0x00..=0x7f => (u16::from(b), 1),
            0xc0..=0xdf => match tail.first() {
                Some(&c) if c & 0xc0 == 0x80 => ((u16::from(b & 0x1f) << 6) | u16::from(c & 0x3f), 2),
                _ => (0xfffd, 1),
            },
            0xe0..=0xef => match (tail.first(), tail.get(1)) {
                (Some(&c), Some(&d)) if c & 0xc0 == 0x80 && d & 0xc0 == 0x80 => {
                    ((u16::from(b & 0x0f) << 12) | (u16::from(c & 0x3f) << 6) | u16::from(d & 0x3f), 3)
                }
                _ => (0xfffd, 1),
            },
            0xf0..=0xf7 => {
                match std::str::from_utf8(rest.get(..4).unwrap_or_default()).ok().and_then(|s| s.chars().next()) {
                    Some(c) => {
                        let mut pair = [0u16; 2];
                        units.extend_from_slice(c.encode_utf16(&mut pair));
                        rest = rest.get(4..).unwrap_or_default();
                        continue;
                    }
                    None => (0xfffd, 1),
                }
            }
            _ => (0xfffd, 1),
        };
        units.push(unit);
        rest = rest.get(used..).unwrap_or_default();
    }
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
pub fn test_render_qr_picture(codes: &[&[u8]]) -> (u32, u32, Vec<u8>) {
    let drawn: Vec<(usize, Vec<bool>)> = codes.iter().map(|c| crate::qr::encode_byte_qr(c)).collect();
    let (scale, margin) = (4usize, 16usize);
    let side = drawn.iter().map(|(dim, _)| *dim).max().unwrap_or(21) * scale;
    let w = margin + drawn.len() * (side + margin);
    let h = side + 2 * margin;
    let mut pixels = vec![255u8; w * h];
    for (k, (dim, mat)) in drawn.iter().enumerate() {
        let left = margin + k * (side + margin);
        for y in 0..dim * scale {
            for x in 0..dim * scale {
                if mat[(y / scale) * dim + x / scale] {
                    pixels[(margin + y) * w + left + x] = 0;
                }
            }
        }
    }
    (w as u32, h as u32, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKETCH_PENCIL: &str = "SVBCWgACIuJjZGBiYmBgjGcAkgwM6kJA4qijWlqa0wcGBrsdgW9AovYNDAw2yte5QGxbnzNn7YH0CgUhWRANk0cG6HxiALoeu5kzZwEpgQ0vLM0yj96+0vIlxGHipyo3kNhSfwbHlQ+jWflVjyR/vF3iycAbnJ1akpyhEJCal5yZA9L+Hwjsoc51WIDVRkxj0MB+/xhN24fu6yA8JhQH2hsk+YEEYU5Hcj42MaB7/s0EAA==";
    const MANGA_LINEART: &str = "SVBCWgACI0RjZGBiYmBgnMgAJBkY1EVBpMNmY2PHBQxw4ADFzpYMDDbK17nsGxgYXigIyILkQGx0gE0MHeznOXMWnx4HCCXwwfYL70wJx3BB2XnXthf8XAgSW+rP4LjyYTQrv+qR5I+3SzwZ5HMT89ITFXIy81ITi0oUNApS8xQKilKLi0uLUjUfzVkBMuk/ENgDaVufM2cdFjBgA5gGo3tMcuYsBI8JRc4uSmYNTBDkGSQPYRPD4IPNOHPmLAhD3PsvHQA=";

    #[test]
    fn decodes_real_ibis_payload_and_round_trips_through_qr_image() {
        let sketch = crate::base64::decode(SKETCH_PENCIL).unwrap();
        let manga = crate::base64::decode(MANGA_LINEART).unwrap();
        let (w, h, grey) = test_render_qr_picture(&[&sketch, &manga]);
        let brushes = read_picture(w as usize, h as usize, &grey);
        assert_eq!(brushes.len(), 2);
        assert_eq!(brushes[0].name, "Sketch Pencil");
        assert_eq!(brushes[1].name, "manga lineart (pen pressure)\u{2728}");

        // Inverted polarity (light on dark) decodes identically.
        let inverted: Vec<u8> = grey.iter().map(|v| 255 - v).collect();
        let brushes_inv = read_picture(w as usize, h as usize, &inverted);
        assert_eq!(brushes_inv.len(), 2);
        assert_eq!(brushes_inv[0].name, "Sketch Pencil");

        // Error correction survives a corrupted patch inside the QR data area.
        let mut damaged = grey.clone();
        for y in 40..52 {
            for x in 60..72 {
                damaged[y * w as usize + x] = 255;
            }
        }
        let brushes_fixed = read_picture(w as usize, h as usize, &damaged);
        assert_eq!(brushes_fixed.len(), 2);
        assert_eq!(brushes_fixed[0].name, "Sketch Pencil");
    }

    #[test]
    fn rejects_non_ibis_payload_and_invalid_chunk() {
        assert!(read_code(b"https://example.com").is_none());
        assert!(read_code(b"IPBZ\x00\x02\x23\x00bad").is_none());
    }
}
