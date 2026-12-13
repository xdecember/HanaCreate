//! Cropping and resizing the canvas: where the new canvas's pixels come from on the old one, and
//! the pixels resampled.

use crate::document::canvas_edge_most;
use crate::geom::{Affine, Vec2};
use std::fmt;

#[derive(Debug)]
pub enum ResampleError {
    OutputSizeOverflow,
    Allocation(std::collections::TryReserveError),
}

impl fmt::Display for ResampleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutputSizeOverflow => formatter.write_str("crop output byte size overflowed"),
            Self::Allocation(error) => write!(formatter, "could not allocate crop output: {error}"),
        }
    }
}

impl std::error::Error for ResampleError {}

/// A new canvas: its size, and the map from its pixels to the old canvas's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub width: u32,
    pub height: u32,
    pub to_old: Affine,
}

/// Keeping the rectangle `rect` (x, y, width, height on the old canvas; it may reach past the
/// edges), turned by `angle` radians about its centre. `size` resamples what is kept to that many
/// pixels; otherwise it keeps a pixel for each of the old canvas's.
pub fn crop(rect: [f32; 4], angle: f32, size: Option<(u32, u32)>) -> Crop {
    let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
    let [x, y] = [finite(rect[0], 0.0), finite(rect[1], 0.0)];
    let most = canvas_edge_most();
    let max = most as f32;
    let (w, h) = (finite(rect[2], 1.0).clamp(1.0, max), finite(rect[3], 1.0).clamp(1.0, max));
    let (width, height) = size.unwrap_or((w.round() as u32, h.round() as u32));
    let (width, height) = (width.clamp(1, most), height.clamp(1, most));
    let (fw, fh) = (width as f32, height as f32);
    // a new pixel, about the new canvas's middle, scaled to the rectangle, turned, and placed
    let to_old = Affine::translate(Vec2::new(-fw / 2.0, -fh / 2.0))
        .then(Affine { a: w / fw, d: h / fh, ..Affine::IDENTITY })
        .then(Affine::rotate(finite(angle, 0.0)))
        .then(Affine::translate(Vec2::new(x + w / 2.0, y + h / 2.0)));
    Crop { width, height, to_old }
}

impl Crop {
    /// Where the new canvas's top left is on the old one, when the crop only moves the pixels by
    /// whole pixels (each kept as it is); none when it turns or resizes them.
    pub fn whole_pixels(&self) -> Option<(i64, i64)> {
        let m = self.to_old;
        let whole = |v: f32| (v - v.round()).abs() < 1e-4;
        (m.a == 1.0 && m.b == 0.0 && m.c == 0.0 && m.d == 1.0 && whole(m.e) && whole(m.f))
            .then(|| (m.e.round() as i64, m.f.round() as i64))
    }
}

/// `src` (premultiplied RGBA8, `sw` × `sh`) seen through `crop`: bilinear, transparent past its
/// edges. A move by whole pixels copies them as they are.
pub fn resample(src: &[u8], sw: u32, sh: u32, crop: &Crop) -> Vec<u8> {
    let byte_len = crop.width as usize * crop.height as usize * 4;
    resample_into(src, sw, sh, crop, vec![0; byte_len])
}

/// Resamples with checked dimensions and a fallible output allocation. Resource-sensitive crop
/// callers should use this instead of allowing an allocation failure to abort the process.
pub fn try_resample(src: &[u8], sw: u32, sh: u32, crop: &Crop) -> Result<Vec<u8>, ResampleError> {
    let byte_len = (crop.width as usize)
        .checked_mul(crop.height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(ResampleError::OutputSizeOverflow)?;
    let mut out = Vec::new();
    out.try_reserve_exact(byte_len).map_err(ResampleError::Allocation)?;
    out.resize(byte_len, 0);
    Ok(resample_into(src, sw, sh, crop, out))
}

fn resample_into(src: &[u8], sw: u32, sh: u32, crop: &Crop, mut out: Vec<u8>) -> Vec<u8> {
    let (w, h) = (crop.width as usize, crop.height as usize);
    let m = crop.to_old;
    if let Some((dx, dy)) = crop.whole_pixels() {
        for y in 0..h {
            let sy = y as i64 + dy;
            if sy < 0 || sy >= i64::from(sh) {
                continue;
            }
            // the part of the row that lands on the old canvas
            let x0 = (-dx).clamp(0, w as i64) as usize;
            let x1 = (i64::from(sw) - dx).clamp(0, w as i64) as usize;
            if x1 <= x0 {
                continue;
            }
            let from = ((sy as usize) * sw as usize + (x0 as i64 + dx) as usize) * 4;
            let to = (y * w + x0) * 4;
            let n = (x1 - x0) * 4;
            if let (Some(dst), Some(s)) = (out.get_mut(to..to + n), src.get(from..from + n)) {
                dst.copy_from_slice(s);
            }
        }
        return out;
    }
    let pixel = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= i64::from(sw) || y >= i64::from(sh) {
            return [0.0; 4];
        }
        let i = ((y as usize) * sw as usize + x as usize) * 4;
        src.get(i..i + 4).and_then(|p| <[u8; 4]>::try_from(p).ok()).map_or([0.0; 4], |p| p.map(f32::from))
    };
    // Work one row at a time. Keeping every row's temporary buffer alive in parallel multiplies
    // peak memory by the worker count, exactly when crop is already under memory pressure.
    for y in 0..h {
        let row_start = y * w * 4;
        for x in 0..w {
            let p = m.apply(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
            let (fx, fy) = (p.x - 0.5, p.y - 0.5);
            let (x0, y0) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - x0, fy - y0);
            let (ix, iy) = (x0 as i64, y0 as i64);
            let (a, b, c, d) = (pixel(ix, iy), pixel(ix + 1, iy), pixel(ix, iy + 1), pixel(ix + 1, iy + 1));
            let Some(destination) = out.get_mut(row_start + x * 4..row_start + x * 4 + 4) else {
                continue;
            };
            for (channel, value) in destination.iter_mut().enumerate() {
                let at = |sample: [f32; 4]| sample.get(channel).copied().unwrap_or_default();
                let top = at(a) + (at(b) - at(a)) * tx;
                let bottom = at(c) + (at(d) - at(c)) * tx;
                *value = (top + (bottom - top) * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32) -> Vec<u8> {
        (0..w * h).flat_map(|i| [(i % w) as u8 * 10, (i / w) as u8 * 10, 0, 255]).collect()
    }

    #[test]
    fn fallible_resampling_rejects_output_size_overflow_before_allocating() {
        let crop = Crop { width: u32::MAX, height: u32::MAX, to_old: Affine::IDENTITY };
        assert!(matches!(try_resample(&[], 0, 0, &crop), Err(ResampleError::OutputSizeOverflow)));
    }

    #[test]
    fn fallible_resampling_matches_the_compatibility_entry_point() {
        let src = picture(8, 6);
        let crop = crop([2.0, 1.0, 4.0, 3.0], 0.0, None);
        assert_eq!(try_resample(&src, 8, 6, &crop).unwrap(), resample(&src, 8, 6, &crop));
    }

    #[test]
    fn a_crop_keeps_the_rectangle() {
        let src = picture(8, 6);
        let c = crop([2.0, 1.0, 4.0, 3.0], 0.0, None);
        assert_eq!((c.width, c.height), (4, 3));
        let out = resample(&src, 8, 6, &c);
        // the new top left is the old (2, 1)
        assert_eq!(&out[..4], &[20, 10, 0, 255]);
        assert_eq!(&out[(2 * 4 + 3) * 4..(2 * 4 + 3) * 4 + 4], &[50, 30, 0, 255]);
    }

    #[test]
    fn past_the_edges_is_transparent_and_resampling_scales() {
        let src = picture(4, 4);
        let c = crop([-2.0, 0.0, 6.0, 4.0], 0.0, None);
        let out = resample(&src, 4, 4, &c);
        assert_eq!(c.width, 6);
        assert_eq!(&out[..4], &[0, 0, 0, 0]);
        assert_eq!(&out[2 * 4..2 * 4 + 4], &[0, 0, 0, 255]);
        // the whole of it at twice the size: a flat colour stays flat
        let flat = [9u8, 9, 9, 255].repeat(16);
        let c = crop([0.0, 0.0, 4.0, 4.0], 0.0, Some((8, 8)));
        let out = resample(&flat, 4, 4, &c);
        assert_eq!(out.len(), 8 * 8 * 4);
        assert_eq!(&out[(3 * 8 + 3) * 4..(3 * 8 + 3) * 4 + 4], &[9, 9, 9, 255]);
    }

    #[test]
    fn a_half_turn_reverses_the_picture() {
        let src = picture(4, 2);
        let c = crop([0.0, 0.0, 4.0, 2.0], std::f32::consts::PI, None);
        let out = resample(&src, 4, 2, &c);
        // the new top left is the old bottom right
        assert_eq!(&out[..4], &[30, 10, 0, 255]);
    }
}
