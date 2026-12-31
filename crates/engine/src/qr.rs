//! Pure-Rust ISO/IEC 18004 QR code detector and byte-mode decoder for versions 1 through 20.
//!
//! Designed for zero-dependency offline builds (screenshots and photos of shared brush QR codes)
//! without requiring external QR crates. Handles dark-on-light images, multiple QR codes in one
//! frame, all 8 mask patterns, all 4 error-correction levels, and Reed-Solomon error correction.

/// A decoded QR code symbol with its approximate center and side length in input pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedQr {
    pub x: f32,
    pub y: f32,
    pub side: f32,
    pub bytes: Vec<u8>,
}

/// Detect and decode QR codes in a row-major 8-bit grayscale image (`0` black, `255` white).
pub fn decode_grey(width: usize, height: usize, grey: &[u8]) -> Vec<DecodedQr> {
    if width < 21 || height < 21 || width.checked_mul(height).is_none_or(|n| grey.len() < n) {
        return Vec::new();
    }
    let otsu = otsu_threshold(grey, width * height);
    let mut results = decode_with_binary(&binarize_uniform(grey, otsu, width * height), width, height);
    if results.is_empty() {
        let adaptive = adaptive_threshold(grey, width, height);
        results = decode_with_binary(&binarize(grey, &adaptive, width, height), width, height);
    }
    results
}

fn otsu_threshold(grey: &[u8], len: usize) -> u8 {
    let mut hist = [0u64; 256];
    for &px in grey.iter().take(len) {
        if let Some(slot) = hist.get_mut(usize::from(px)) {
            *slot += 1;
        }
    }
    let total = len as f64;
    let sum_all: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let mut sum_bg = 0.0;
    let mut weight_bg = 0.0;
    let mut max_var = -1.0;
    let mut best = 128u8;
    for (t, &count) in hist.iter().enumerate() {
        weight_bg += count as f64;
        if weight_bg <= 0.0 {
            continue;
        }
        let weight_fg = total - weight_bg;
        if weight_fg <= 0.0 {
            break;
        }
        sum_bg += t as f64 * count as f64;
        let mean_bg = sum_bg / weight_bg;
        let mean_fg = (sum_all - sum_bg) / weight_fg;
        let diff = mean_bg - mean_fg;
        let var = weight_bg * weight_fg * diff * diff;
        if var > max_var {
            max_var = var;
            best = t as u8;
        }
    }
    best
}

fn binarize_uniform(grey: &[u8], threshold: u8, len: usize) -> Vec<bool> {
    grey.iter().take(len).map(|&g| g <= threshold).collect()
}

fn decode_with_binary(binary: &[bool], width: usize, height: usize) -> Vec<DecodedQr> {
    let finders = find_finders(binary, width, height);
    if finders.len() < 3 {
        return Vec::new();
    }
    let mut results = Vec::new();
    let mut used = vec![false; finders.len()];
    let triads = find_triads(&finders);
    for (ul, ur, dl) in triads {
        if used.get(ul).copied().unwrap_or(true)
            || used.get(ur).copied().unwrap_or(true)
            || used.get(dl).copied().unwrap_or(true)
        {
            continue;
        }
        let (Some(p_ul), Some(p_ur), Some(p_dl)) = (finders.get(ul), finders.get(ur), finders.get(dl)) else {
            continue;
        };
        if let Some(decoded) = decode_triad(binary, width, height, p_ul, p_ur, p_dl) {
            if let Some(slot) = used.get_mut(ul) {
                *slot = true;
            }
            if let Some(slot) = used.get_mut(ur) {
                *slot = true;
            }
            if let Some(slot) = used.get_mut(dl) {
                *slot = true;
            }
            results.push(decoded);
        }
    }
    results
}

#[derive(Clone, Copy, Debug)]
struct Finder {
    x: f32,
    y: f32,
    module: f32,
    hits: usize,
}

fn adaptive_threshold(grey: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut integral = vec![0u64; (width + 1) * (height + 1)];
    let stride = width + 1;
    for y in 0..height {
        let mut row_sum = 0u64;
        for x in 0..width {
            let px = u64::from(grey.get(y * width + x).copied().unwrap_or(255));
            row_sum += px;
            let above = integral.get(y * stride + x + 1).copied().unwrap_or(0);
            if let Some(cell) = integral.get_mut((y + 1) * stride + x + 1) {
                *cell = above + row_sum;
            }
        }
    }
    let radius = (width.min(height) / 16).clamp(8, 32);
    let mut out = vec![128u8; width * height];
    for y in 0..height {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius + 1).min(height);
        for x in 0..width {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius + 1).min(width);
            let a = integral.get(y0 * stride + x0).copied().unwrap_or(0);
            let b = integral.get(y0 * stride + x1).copied().unwrap_or(0);
            let c = integral.get(y1 * stride + x0).copied().unwrap_or(0);
            let d = integral.get(y1 * stride + x1).copied().unwrap_or(0);
            let count = ((x1 - x0) * (y1 - y0)).max(1) as u64;
            let mean = (d + a).saturating_sub(b + c) / count;
            if let Some(slot) = out.get_mut(y * width + x) {
                *slot = mean.saturating_sub(4).min(255) as u8;
            }
        }
    }
    out
}

fn binarize(grey: &[u8], threshold: &[u8], width: usize, height: usize) -> Vec<bool> {
    let mut out = vec![false; width * height];
    for i in 0..width * height {
        let g = grey.get(i).copied().unwrap_or(255);
        let t = threshold.get(i).copied().unwrap_or(128);
        if let Some(slot) = out.get_mut(i) {
            *slot = g < t;
        }
    }
    out
}

fn is_dark(binary: &[bool], width: usize, height: usize, x: isize, y: isize) -> bool {
    if x < 0 || y < 0 {
        return false;
    }
    let (ux, uy) = (x as usize, y as usize);
    if ux >= width || uy >= height {
        return false;
    }
    binary.get(uy * width + ux).copied().unwrap_or(false)
}

fn is_finder_ratio(counts: [usize; 5]) -> Option<f32> {
    let total: usize = counts.iter().sum();
    if total < 7 {
        return None;
    }
    let unit = total as f32 / 7.0;
    let tol = unit * 0.65;
    let expected = [unit, unit, unit * 3.0, unit, unit];
    for (c, e) in counts.iter().zip(expected.iter()) {
        if (*c as f32 - *e).abs() > tol * if *e > unit * 2.0 { 1.5 } else { 1.0 } {
            return None;
        }
    }
    Some(unit)
}

fn push_run(counts: &mut [usize; 5], value: usize) {
    let [_, b, c, d, e] = *counts;
    *counts = [b, c, d, e, value];
}

fn cross_check_vertical(binary: &[bool], width: usize, height: usize, cx: usize, cy: usize, horiz_total: usize) -> Option<(f32, f32)> {
    let (mut c0, mut c1, mut c2, mut c3, mut c4) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut y = cy as isize;
    while y >= 0 && is_dark(binary, width, height, cx as isize, y) {
        c2 += 1;
        y -= 1;
    }
    if y < 0 {
        return None;
    }
    while y >= 0 && !is_dark(binary, width, height, cx as isize, y) {
        c1 += 1;
        y -= 1;
    }
    if y < 0 {
        return None;
    }
    while y >= 0 && is_dark(binary, width, height, cx as isize, y) {
        c0 += 1;
        y -= 1;
    }
    y = cy as isize + 1;
    while y < height as isize && is_dark(binary, width, height, cx as isize, y) {
        c2 += 1;
        y += 1;
    }
    while y < height as isize && !is_dark(binary, width, height, cx as isize, y) {
        c3 += 1;
        y += 1;
    }
    while y < height as isize && is_dark(binary, width, height, cx as isize, y) {
        c4 += 1;
        y += 1;
    }
    let counts = [c0, c1, c2, c3, c4];
    let total: usize = counts.iter().sum();
    if total * 5 >= horiz_total * 2 && horiz_total * 5 >= total * 2 {
        let unit = is_finder_ratio(counts)?;
        let center_y = (y as f32) - (c4 + c3) as f32 - c2 as f32 / 2.0;
        Some((center_y, unit))
    } else {
        None
    }
}

fn find_finders(binary: &[bool], width: usize, height: usize) -> Vec<Finder> {
    let mut candidates: Vec<Finder> = Vec::new();
    let step = (height / 240).max(1);
    let mut y = 0;
    while y < height {
        let mut counts = [0usize; 5];
        let mut current = false;
        let mut run = 0usize;
        for x in 0..=width {
            let dark = x < width && binary.get(y * width + x).copied().unwrap_or(false);
            if x == 0 {
                current = dark;
                run = 1;
                continue;
            }
            if dark == current && x < width {
                run += 1;
            } else {
                push_run(&mut counts, run);
                run = 1;
                if current && let Some(h_unit) = is_finder_ratio(counts) {
                    let h_total: usize = counts.iter().sum();
                    let [_, _, c2, c3, c4] = counts;
                    let cx_f = x as f32 - (c4 + c3) as f32 - c2 as f32 / 2.0;
                    let cx = cx_f.round() as usize;
                    if let Some((cy, v_unit)) = cross_check_vertical(binary, width, height, cx, y, h_total) {
                        let module = (h_unit + v_unit) * 0.5;
                        merge_finder(&mut candidates, cx_f, cy, module);
                    }
                }
                current = dark;
            }
        }
        y += step;
    }
    let keep_single = candidates.len() <= 6;
    candidates.retain(|f| f.hits >= 2 || keep_single);
    candidates.sort_by(|a, b| b.hits.cmp(&a.hits));
    candidates
}

fn merge_finder(candidates: &mut Vec<Finder>, x: f32, y: f32, module: f32) {
    for f in candidates.iter_mut() {
        let tol = (f.module * 2.5).max(3.0);
        if (f.x - x).abs() <= tol && (f.y - y).abs() <= tol && (f.module - module).abs() <= f.module.max(module) * 0.5 {
            let n = f.hits as f32;
            f.x = (f.x * n + x) / (n + 1.0);
            f.y = (f.y * n + y) / (n + 1.0);
            f.module = (f.module * n + module) / (n + 1.0);
            f.hits += 1;
            return;
        }
    }
    candidates.push(Finder { x, y, module, hits: 1 });
}

fn dist(a: &Finder, b: &Finder) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn find_triads(finders: &[Finder]) -> Vec<(usize, usize, usize)> {
    let mut triads: Vec<(f32, usize, usize, usize)> = Vec::new();
    let n = finders.len().min(48);
    for i in 0..n {
        let Some(p_i) = finders.get(i) else { continue };
        for j in (i + 1)..n {
            let Some(p_j) = finders.get(j) else { continue };
            let mod_ratio = p_i.module.max(p_j.module) / p_i.module.min(p_j.module).max(0.1);
            if mod_ratio > 1.45 {
                continue;
            }
            for k in (j + 1)..n {
                let Some(p_k) = finders.get(k) else { continue };
                let min_m = p_i.module.min(p_j.module).min(p_k.module).max(0.1);
                let max_m = p_i.module.max(p_j.module).max(p_k.module);
                if max_m / min_m > 1.45 {
                    continue;
                }
                let d_ij = dist(p_i, p_j);
                let d_jk = dist(p_j, p_k);
                let d_ki = dist(p_k, p_i);
                let (ul, a, b, da, db, hyp) = if d_jk >= d_ij && d_jk >= d_ki {
                    (i, j, k, d_ij, d_ki, d_jk)
                } else if d_ki >= d_ij && d_ki >= d_jk {
                    (j, i, k, d_ij, d_jk, d_ki)
                } else {
                    (k, i, j, d_ki, d_jk, d_ij)
                };
                if da < min_m * 10.0 || db < min_m * 10.0 {
                    continue;
                }
                let leg_ratio = da.max(db) / da.min(db).max(1.0);
                if leg_ratio > 1.35 {
                    continue;
                }
                let cos = (da * da + db * db - hyp * hyp) / (2.0 * da * db).max(1.0);
                if cos.abs() > 0.35 {
                    continue;
                }
                let (Some(p_ul), Some(p_a), Some(p_b)) = (finders.get(ul), finders.get(a), finders.get(b)) else {
                    continue;
                };
                // Cross product (A - UL) x (B - UL): positive means A is UR and B is DL in screen coords (y down).
                let cross = (p_a.x - p_ul.x) * (p_b.y - p_ul.y) - (p_a.y - p_ul.y) * (p_b.x - p_ul.x);
                let (ur, dl) = if cross >= 0.0 { (a, b) } else { (b, a) };
                let score = cos.abs() + (leg_ratio - 1.0) + (max_m / min_m - 1.0);
                triads.push((score, ul, ur, dl));
            }
        }
    }
    triads.sort_by(|x, y| x.0.total_cmp(&y.0));
    triads.into_iter().map(|(_, ul, ur, dl)| (ul, ur, dl)).collect()
}

fn decode_triad(
    binary: &[bool],
    width: usize,
    height: usize,
    ul: &Finder,
    ur: &Finder,
    dl: &Finder,
) -> Option<DecodedQr> {
    let avg_mod = (ul.module + ur.module + dl.module) / 3.0;
    let d_x = dist(ul, ur);
    let d_y = dist(ul, dl);
    let approx_dim = (((d_x + d_y) * 0.5) / avg_mod).round() as isize + 7;
    let base_version = ((approx_dim - 17) as f32 / 4.0).round().clamp(1.0, 20.0) as usize;
    let mut versions = vec![base_version];
    for delta in [-1isize, 1] {
        let v = base_version as isize + delta;
        if (1..=20).contains(&v) {
            versions.push(v as usize);
        }
    }
    for version in versions {
        let dim = 17 + 4 * version;
        let span = (dim - 7) as f32;
        let ux = (ur.x - ul.x) / span;
        let uy = (ur.y - ul.y) / span;
        let vx = (dl.x - ul.x) / span;
        let vy = (dl.y - ul.y) / span;
        let ox = ul.x - 3.0 * (ux + vx);
        let oy = ul.y - 3.0 * (uy + vy);
        let mut matrix = sample_affine(binary, width, height, dim, ox, oy, ux, uy, vx, vy);
        let decoded = decode_matrix(&matrix, version);
        if decoded.is_some() {
            return decoded.map(|bytes| DecodedQr {
                x: (ur.x + dl.x) * 0.5,
                y: (ur.y + dl.y) * 0.5,
                side: (d_x + d_y) * 0.5 + 7.0 * avg_mod,
                bytes,
            });
        }
        // Refine corner estimate with alignment pattern when available (versions >= 2).
        if version >= 2
            && let Some((ax, ay)) = find_alignment_center(binary, width, height, ox, oy, ux, uy, vx, vy, dim, avg_mod)
        {
            let corners_src = [(3.5, 3.5), (dim as f32 - 3.5, 3.5), (3.5, dim as f32 - 3.5), (dim as f32 - 6.5, dim as f32 - 6.5)];
            let corners_dst = [(ul.x, ul.y), (ur.x, ur.y), (dl.x, dl.y), (ax, ay)];
            if let Some(h) = homography(corners_src, corners_dst) {
                matrix = sample_homography(binary, width, height, dim, h);
                if let Some(bytes) = decode_matrix(&matrix, version) {
                    return Some(DecodedQr {
                        x: (ur.x + dl.x) * 0.5,
                        y: (ur.y + dl.y) * 0.5,
                        side: (d_x + d_y) * 0.5 + 7.0 * avg_mod,
                        bytes,
                    });
                }
            }
        }
    }
    None
}

fn sample_affine(
    binary: &[bool],
    width: usize,
    height: usize,
    dim: usize,
    ox: f32,
    oy: f32,
    ux: f32,
    uy: f32,
    vx: f32,
    vy: f32,
) -> Vec<bool> {
    let mut matrix = vec![false; dim * dim];
    for r in 0..dim {
        for c in 0..dim {
            let x = (ox + c as f32 * ux + r as f32 * vx).round() as isize;
            let y = (oy + c as f32 * uy + r as f32 * vy).round() as isize;
            if let Some(slot) = matrix.get_mut(r * dim + c) {
                *slot = is_dark(binary, width, height, x, y);
            }
        }
    }
    matrix
}

fn sample_homography(binary: &[bool], width: usize, height: usize, dim: usize, h: [f64; 9]) -> Vec<bool> {
    let mut matrix = vec![false; dim * dim];
    for r in 0..dim {
        for c in 0..dim {
            let sx = c as f64 + 0.5;
            let sy = r as f64 + 0.5;
            let denom = h.get(6).copied().unwrap_or(0.0) * sx + h.get(7).copied().unwrap_or(0.0) * sy + h.get(8).copied().unwrap_or(1.0);
            if denom.abs() < 1e-9 {
                continue;
            }
            let x = ((h.get(0).copied().unwrap_or(0.0) * sx + h.get(1).copied().unwrap_or(0.0) * sy + h.get(2).copied().unwrap_or(0.0)) / denom).round() as isize;
            let y = ((h.get(3).copied().unwrap_or(0.0) * sx + h.get(4).copied().unwrap_or(0.0) * sy + h.get(5).copied().unwrap_or(0.0)) / denom).round() as isize;
            if let Some(slot) = matrix.get_mut(r * dim + c) {
                *slot = is_dark(binary, width, height, x, y);
            }
        }
    }
    matrix
}

fn find_alignment_center(
    binary: &[bool],
    width: usize,
    height: usize,
    ox: f32,
    oy: f32,
    ux: f32,
    uy: f32,
    vx: f32,
    vy: f32,
    dim: usize,
    module: f32,
) -> Option<(f32, f32)> {
    let target = (dim as f32 - 6.5).max(0.0);
    let est_x = ox + target * (ux + vx);
    let est_y = oy + target * (uy + vy);
    let search = (module * 4.0).round() as isize;
    let cx = est_x.round() as isize;
    let cy = est_y.round() as isize;
    let mut best: Option<(f32, f32, f32)> = None;
    for dy in -search..=search {
        for dx in -search..=search {
            let x = cx + dx;
            let y = cy + dy;
            if !is_dark(binary, width, height, x, y) {
                continue;
            }
            let r = module.round().max(1.0) as isize;
            let mut ring_ok = true;
            for (ox_m, oy_m) in [(-r, 0), (r, 0), (0, -r), (0, r)] {
                if is_dark(binary, width, height, x + ox_m, y + oy_m) {
                    ring_ok = false;
                }
            }
            let r2 = (module * 2.0).round().max(2.0) as isize;
            for (ox_m, oy_m) in [(-r2, 0), (r2, 0), (0, -r2), (0, r2)] {
                if !is_dark(binary, width, height, x + ox_m, y + oy_m) {
                    ring_ok = false;
                }
            }
            if ring_ok {
                let d2 = (dx * dx + dy * dy) as f32;
                if best.is_none_or(|(b, _, _)| d2 < b) {
                    best = Some((d2, x as f32, y as f32));
                }
            }
        }
    }
    best.map(|(_, x, y)| (x, y))
}

fn homography(src: [(f32, f32); 4], dst: [(f32, f32); 4]) -> Option<[f64; 9]> {
    let mut a = [[0.0f64; 9]; 8];
    for (i, (&(sx, sy), &(dx, dy))) in src.iter().zip(dst.iter()).enumerate() {
        let (sx, sy, dx, dy) = (f64::from(sx), f64::from(sy), f64::from(dx), f64::from(dy));
        if let Some(row) = a.get_mut(2 * i) {
            *row = [sx, sy, 1.0, 0.0, 0.0, 0.0, -dx * sx, -dx * sy, dx];
        }
        if let Some(row) = a.get_mut(2 * i + 1) {
            *row = [0.0, 0.0, 0.0, sx, sy, 1.0, -dy * sx, -dy * sy, dy];
        }
    }
    for col in 0..8 {
        let mut pivot = col;
        let mut best = a.get(col).and_then(|r| r.get(col)).copied().unwrap_or(0.0).abs();
        for row in (col + 1)..8 {
            let val = a.get(row).and_then(|r| r.get(col)).copied().unwrap_or(0.0).abs();
            if val > best {
                best = val;
                pivot = row;
            }
        }
        if best < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        let diag = a.get(col).and_then(|r| r.get(col)).copied().unwrap_or(1.0);
        if let Some(row_col) = a.get_mut(col) {
            for v in row_col.iter_mut().skip(col) {
                *v /= diag;
            }
        }
        let pivot_row = a.get(col).copied().unwrap_or([0.0; 9]);
        for row in 0..8 {
            if row == col {
                continue;
            }
            let factor = a.get(row).and_then(|r| r.get(col)).copied().unwrap_or(0.0);
            if let Some(r) = a.get_mut(row) {
                for k in col..9 {
                    if let (Some(dst_v), Some(src_v)) = (r.get_mut(k), pivot_row.get(k)) {
                        *dst_v -= factor * *src_v;
                    }
                }
            }
        }
    }
    let val = |r: usize| a.get(r).and_then(|row| row.get(8)).copied().unwrap_or(0.0);
    Some([val(0), val(1), val(2), val(3), val(4), val(5), val(6), val(7), 1.0])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ecc {
    L,
    M,
    Q,
    H,
}

fn mat_get(matrix: &[bool], dim: usize, r: usize, c: usize) -> bool {
    matrix.get(r * dim + c).copied().unwrap_or(false)
}

fn decode_format(raw: u16) -> Option<(Ecc, u8)> {
    const MASK: u16 = 0x5412;
    const VALID: [u16; 32] = [
        0x5412, 0x5125, 0x5e7c, 0x5b4b, 0x45f9, 0x40ce, 0x4f97, 0x4aa0,
        0x77c4, 0x72f3, 0x7daa, 0x789d, 0x662f, 0x6318, 0x6c41, 0x6976,
        0x1689, 0x13be, 0x1ce7, 0x19d0, 0x0762, 0x0255, 0x0d0c, 0x083b,
        0x355f, 0x3068, 0x3f31, 0x3a06, 0x24b4, 0x2183, 0x2eda, 0x2bed,
    ];
    let mut best: Option<(u32, usize)> = None;
    for (idx, &code) in VALID.iter().enumerate() {
        let d = (raw ^ code).count_ones();
        if d <= 3 && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, idx));
        }
    }
    let (_, idx) = best?;
    let data = idx as u16;
    let _ = MASK;
    let ecc = match (data >> 3) & 3 {
        0 => Ecc::M,
        1 => Ecc::L,
        2 => Ecc::H,
        _ => Ecc::Q,
    };
    let mask = (data & 7) as u8;
    Some((ecc, mask))
}

fn read_format_info(matrix: &[bool], dim: usize) -> Option<(Ecc, u8)> {
    let mut raw1 = 0u16;
    let coords1 = [
        (8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 7), (8, 8),
        (7, 8), (5, 8), (4, 8), (3, 8), (2, 8), (1, 8), (0, 8),
    ];
    for (i, &(r, c)) in coords1.iter().enumerate() {
        if mat_get(matrix, dim, r, c) {
            raw1 |= 1 << i;
        }
    }
    if let Some(info) = decode_format(raw1) {
        return Some(info);
    }
    let mut raw2 = 0u16;
    for i in 0..7 {
        if mat_get(matrix, dim, dim - 1 - i, 8) {
            raw2 |= 1 << i;
        }
    }
    for i in 0..8 {
        if mat_get(matrix, dim, 8, dim - 8 + i) {
            raw2 |= 1 << (7 + i);
        }
    }
    decode_format(raw2)
}

fn mask_bit(mask: u8, r: usize, c: usize) -> bool {
    match mask {
        0 => (r + c) % 2 == 0,
        1 => r % 2 == 0,
        2 => c % 3 == 0,
        3 => (r + c) % 3 == 0,
        4 => (r / 2 + c / 3) % 2 == 0,
        5 => (r * c) % 2 + (r * c) % 3 == 0,
        6 => ((r * c) % 2 + (r * c) % 3) % 2 == 0,
        _ => ((r + c) % 2 + (r * c) % 3) % 2 == 0,
    }
}

fn alignment_positions(version: usize) -> &'static [usize] {
    match version {
        1 => &[],
        2 => &[6, 18],
        3 => &[6, 22],
        4 => &[6, 26],
        5 => &[6, 30],
        6 => &[6, 34],
        7 => &[6, 22, 38],
        8 => &[6, 24, 42],
        9 => &[6, 26, 46],
        10 => &[6, 28, 50],
        11 => &[6, 30, 54],
        12 => &[6, 32, 58],
        13 => &[6, 34, 62],
        14 => &[6, 26, 46, 66],
        15 => &[6, 26, 48, 70],
        16 => &[6, 26, 50, 74],
        17 => &[6, 30, 54, 78],
        18 => &[6, 30, 56, 82],
        19 => &[6, 30, 58, 86],
        20 => &[6, 34, 62, 90],
        _ => &[],
    }
}

fn function_mask(version: usize, dim: usize) -> Vec<bool> {
    let mut f = vec![false; dim * dim];
    let mut mark = |r0: usize, c0: usize, h: usize, w: usize| {
        for r in r0..(r0 + h).min(dim) {
            for c in c0..(c0 + w).min(dim) {
                if let Some(slot) = f.get_mut(r * dim + c) {
                    *slot = true;
                }
            }
        }
    };
    mark(0, 0, 9, 9);
    mark(0, dim.saturating_sub(8), 9, 8);
    mark(dim.saturating_sub(8), 0, 8, 9);
    mark(6, 0, 1, dim);
    mark(0, 6, dim, 1);
    let pos = alignment_positions(version);
    for &r in pos {
        for &c in pos {
            if (r == 6 && c == 6) || (r == 6 && c == dim - 7) || (r == dim - 7 && c == 6) {
                continue;
            }
            mark(r.saturating_sub(2), c.saturating_sub(2), 5, 5);
        }
    }
    if version >= 7 {
        mark(0, dim.saturating_sub(11), 6, 3);
        mark(dim.saturating_sub(11), 0, 3, 6);
    }
    f
}

fn extract_codewords(matrix: &[bool], version: usize, dim: usize, mask: u8) -> Vec<u8> {
    let reserved = function_mask(version, dim);
    let mut codewords = Vec::new();
    let mut byte = 0u8;
    let mut bits = 0u8;
    let mut col = dim as isize - 1;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for i in 0..dim {
            let r = if upward { dim - 1 - i } else { i };
            for offset in 0..2 {
                let c = (col - offset) as usize;
                if reserved.get(r * dim + c).copied().unwrap_or(true) {
                    continue;
                }
                let bit = mat_get(matrix, dim, r, c) ^ mask_bit(mask, r, c);
                byte = (byte << 1) | u8::from(bit);
                bits += 1;
                if bits == 8 {
                    codewords.push(byte);
                    byte = 0;
                    bits = 0;
                }
            }
        }
        upward = !upward;
        col -= 2;
    }
    codewords
}

/// `(ec_per_block, group1_blocks, group1_data, group2_blocks, group2_data)` for versions 1..=20.
fn rs_spec(version: usize, ecc: Ecc) -> Option<(usize, usize, usize, usize, usize)> {
    const TABLE: [[(usize, usize, usize, usize, usize); 4]; 20] = [
        // V1
        [(7, 1, 19, 0, 0), (10, 1, 16, 0, 0), (13, 1, 13, 0, 0), (17, 1, 9, 0, 0)],
        // V2
        [(10, 1, 34, 0, 0), (16, 1, 28, 0, 0), (22, 1, 22, 0, 0), (28, 1, 16, 0, 0)],
        // V3
        [(15, 1, 55, 0, 0), (26, 1, 44, 0, 0), (18, 2, 17, 0, 0), (22, 2, 13, 0, 0)],
        // V4
        [(20, 1, 80, 0, 0), (18, 2, 32, 0, 0), (26, 2, 24, 0, 0), (16, 4, 9, 0, 0)],
        // V5
        [(26, 1, 108, 0, 0), (24, 2, 43, 0, 0), (18, 2, 15, 2, 16), (22, 2, 11, 2, 12)],
        // V6
        [(18, 2, 68, 0, 0), (16, 4, 27, 0, 0), (24, 4, 19, 0, 0), (28, 4, 15, 0, 0)],
        // V7
        [(20, 2, 78, 0, 0), (18, 4, 31, 0, 0), (18, 2, 14, 4, 15), (26, 4, 13, 1, 14)],
        // V8
        [(24, 2, 97, 0, 0), (22, 2, 38, 2, 39), (22, 4, 18, 2, 19), (26, 4, 14, 2, 15)],
        // V9
        [(30, 2, 116, 0, 0), (22, 3, 36, 2, 37), (20, 4, 16, 4, 17), (24, 4, 12, 4, 13)],
        // V10
        [(18, 2, 68, 2, 69), (26, 4, 43, 1, 44), (24, 6, 19, 2, 20), (28, 6, 15, 2, 16)],
        // V11
        [(20, 4, 81, 0, 0), (30, 1, 50, 4, 51), (28, 4, 22, 4, 23), (24, 3, 12, 8, 13)],
        // V12
        [(24, 2, 92, 2, 93), (22, 6, 36, 2, 37), (26, 4, 20, 6, 21), (28, 7, 14, 4, 15)],
        // V13
        [(26, 4, 107, 0, 0), (22, 8, 37, 1, 38), (24, 8, 20, 4, 21), (22, 12, 11, 4, 12)],
        // V14
        [(30, 3, 115, 1, 116), (24, 4, 40, 5, 41), (20, 11, 16, 5, 17), (24, 11, 12, 5, 13)],
        // V15
        [(22, 5, 87, 1, 88), (24, 5, 41, 5, 42), (30, 5, 24, 7, 25), (24, 11, 12, 7, 13)],
        // V16
        [(24, 5, 98, 1, 99), (28, 7, 45, 3, 46), (24, 15, 19, 2, 20), (30, 3, 15, 13, 16)],
        // V17
        [(28, 1, 107, 5, 108), (28, 10, 46, 1, 47), (28, 1, 22, 15, 23), (28, 2, 14, 17, 15)],
        // V18
        [(30, 5, 120, 1, 121), (26, 9, 43, 4, 44), (28, 17, 22, 1, 23), (28, 2, 14, 19, 15)],
        // V19
        [(28, 3, 113, 4, 114), (26, 3, 44, 11, 45), (26, 17, 21, 4, 22), (26, 9, 13, 16, 14)],
        // V20
        [(28, 3, 107, 5, 108), (26, 3, 41, 13, 42), (30, 15, 24, 5, 25), (28, 15, 15, 10, 16)],
    ];
    let col = match ecc {
        Ecc::L => 0,
        Ecc::M => 1,
        Ecc::Q => 2,
        Ecc::H => 3,
    };
    TABLE.get(version.checked_sub(1)?).and_then(|row| row.get(col)).copied()
}

fn decode_matrix(matrix: &[bool], version: usize) -> Option<Vec<u8>> {
    let dim = 17 + 4 * version;
    let (ecc, mask) = read_format_info(matrix, dim)?;
    let raw = extract_codewords(matrix, version, dim, mask);
    let (ec_len, g1_cnt, g1_data, g2_cnt, g2_data) = rs_spec(version, ecc)?;
    let total_blocks = g1_cnt + g2_cnt;
    let total_data = g1_cnt * g1_data + g2_cnt * g2_data;
    let total_codewords = total_data + total_blocks * ec_len;
    if raw.len() < total_codewords {
        return None;
    }
    let mut blocks: Vec<Vec<u8>> = (0..total_blocks)
        .map(|b| {
            let dlen = if b < g1_cnt { g1_data } else { g2_data };
            Vec::with_capacity(dlen + ec_len)
        })
        .collect();
    let mut pos = 0usize;
    let max_data = g1_data.max(g2_data);
    for i in 0..max_data {
        for b in 0..total_blocks {
            let dlen = if b < g1_cnt { g1_data } else { g2_data };
            if i < dlen {
                let cw = raw.get(pos).copied()?;
                pos += 1;
                if let Some(block) = blocks.get_mut(b) {
                    block.push(cw);
                }
            }
        }
    }
    for _ in 0..ec_len {
        for b in 0..total_blocks {
            let cw = raw.get(pos).copied()?;
            pos += 1;
            if let Some(block) = blocks.get_mut(b) {
                block.push(cw);
            }
        }
    }
    let mut data = Vec::with_capacity(total_data);
    for (b, block) in blocks.iter_mut().enumerate() {
        let dlen = if b < g1_cnt { g1_data } else { g2_data };
        rs_correct(block, ec_len)?;
        data.extend(block.iter().take(dlen).copied());
    }
    parse_byte_payload(&data, version)
}

const GF_TABLES: ([u8; 512], [u8; 256]) = {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut x = 1u16;
    let mut i = 0usize;
    while i < 255 {
        exp[i] = x as u8;
        exp[i + 255] = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x100 != 0 {
            x ^= 0x11d;
        }
        i += 1;
    }
    (exp, log)
};

fn gf_mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        return 0;
    }
    let la = usize::from(GF_TABLES.1.get(usize::from(a)).copied().unwrap_or(0));
    let lb = usize::from(GF_TABLES.1.get(usize::from(b)).copied().unwrap_or(0));
    GF_TABLES.0.get(la + lb).copied().unwrap_or(0)
}

fn gf_inv(a: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    let la = usize::from(GF_TABLES.1.get(usize::from(a)).copied().unwrap_or(0));
    GF_TABLES.0.get(255 - la).copied().unwrap_or(1)
}

fn poly_eval(poly: &[u8], x: u8) -> u8 {
    let mut acc = 0u8;
    for &c in poly {
        acc = gf_mul(acc, x) ^ c;
    }
    acc
}

fn rs_correct(msg: &mut [u8], ec_len: usize) -> Option<()> {
    let mut synd = vec![0u8; ec_len];
    let mut has_error = false;
    for (i, slot) in synd.iter_mut().enumerate() {
        let alpha_i = GF_TABLES.0.get(i).copied().unwrap_or(1);
        let s = poly_eval(msg, alpha_i);
        *slot = s;
        if s != 0 {
            has_error = true;
        }
    }
    if !has_error {
        return Some(());
    }
    // Berlekamp-Massey for error locator polynomial lambda (ascending powers: lambda[0] = 1).
    let mut c = vec![1u8];
    let mut b = vec![1u8];
    let mut l = 0usize;
    let mut m = 1usize;
    let mut bb = 1u8;
    for n in 0..ec_len {
        let mut d = synd.get(n).copied().unwrap_or(0);
        for i in 1..=l {
            let ci = c.get(i).copied().unwrap_or(0);
            let si = synd.get(n - i).copied().unwrap_or(0);
            d ^= gf_mul(ci, si);
        }
        if d == 0 {
            m += 1;
        } else {
            let t = c.clone();
            let coef = gf_mul(d, gf_inv(bb));
            let needed = b.len() + m;
            if c.len() < needed {
                c.resize(needed, 0);
            }
            for (i, &bi) in b.iter().enumerate() {
                if let Some(slot) = c.get_mut(i + m) {
                    *slot ^= gf_mul(coef, bi);
                }
            }
            if 2 * l <= n {
                l = n + 1 - l;
                b = t;
                bb = d;
                m = 1;
            } else {
                m += 1;
            }
        }
    }
    if l * 2 > ec_len {
        return None;
    }
    // Chien search for error positions (0 is highest-degree coefficient in `msg`).
    let msg_len = msg.len();
    let mut err_pos = Vec::new();
    let mut err_x_inv = Vec::new();
    for i in 0..msg_len {
        let x_inv = GF_TABLES.0.get((255 - (i % 255)) % 255).copied().unwrap_or(1);
        let mut val = 0u8;
        let mut p = 1u8;
        for &coeff in &c {
            val ^= gf_mul(coeff, p);
            p = gf_mul(p, x_inv);
        }
        if val == 0 {
            err_pos.push(msg_len - 1 - i);
            err_x_inv.push(x_inv);
        }
    }
    if err_pos.len() != l {
        return None;
    }
    // Error evaluator omega = (synd * lambda) mod x^ec_len.
    let mut omega = vec![0u8; ec_len];
    for (i, &si) in synd.iter().enumerate() {
        for (j, &cj) in c.iter().enumerate() {
            if let Some(slot) = omega.get_mut(i + j) {
                *slot ^= gf_mul(si, cj);
            }
        }
    }
    for (&pos, &x_inv) in err_pos.iter().zip(err_x_inv.iter()) {
        let mut num = 0u8;
        let mut p = 1u8;
        for &o in &omega {
            num ^= gf_mul(o, p);
            p = gf_mul(p, x_inv);
        }
        let mut denom = 0u8;
        let mut p_odd = 1u8;
        let mut i = 1usize;
        while i < c.len() {
            denom ^= gf_mul(c.get(i).copied().unwrap_or(0), p_odd);
            p_odd = gf_mul(p_odd, gf_mul(x_inv, x_inv));
            i += 2;
        }
        if denom == 0 {
            return None;
        }
        let mag = gf_mul(gf_mul(gf_inv(x_inv), num), gf_inv(denom));
        if let Some(slot) = msg.get_mut(pos) {
            *slot ^= mag;
        }
    }
    for i in 0..ec_len {
        let alpha_i = GF_TABLES.0.get(i).copied().unwrap_or(1);
        if poly_eval(msg, alpha_i) != 0 {
            return None;
        }
    }
    Some(())
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BitReader<'a> {
    fn read(&mut self, count: usize) -> Option<usize> {
        if self.pos + count > self.data.len() * 8 {
            return None;
        }
        let mut out = 0usize;
        for _ in 0..count {
            let byte = self.data.get(self.pos / 8).copied()?;
            let bit = (byte >> (7 - (self.pos % 8))) & 1;
            out = (out << 1) | usize::from(bit);
            self.pos += 1;
        }
        Some(out)
    }
}

fn parse_byte_payload(data: &[u8], version: usize) -> Option<Vec<u8>> {
    let mut reader = BitReader { data, pos: 0 };
    let mut out = Vec::new();
    let count_bits = if version <= 9 { 8 } else { 16 };
    while let Some(mode) = reader.read(4) {
        match mode {
            0 => break,
            7 => {
                // ECI designator: 1, 2, or 3 bytes.
                let first = reader.read(8)?;
                if first & 0x80 != 0 {
                    let _ = reader.read(8)?;
                    if first & 0x40 != 0 {
                        let _ = reader.read(8)?;
                    }
                }
            }
            4 => {
                let len = reader.read(count_bits)?;
                for _ in 0..len {
                    out.push(reader.read(8)? as u8);
                }
            }
            _ => break,
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
pub(crate) fn encode_byte_qr(payload: &[u8]) -> (usize, Vec<bool>) {
    let mut ver = 1usize;
    let mut spec = rs_spec(ver, Ecc::M).unwrap();
    loop {
        let cap_bytes = spec.1 * spec.2 + spec.3 * spec.4;
        let header_bits = 4 + if ver <= 9 { 8 } else { 16 };
        if header_bits + payload.len() * 8 <= cap_bytes * 8 {
            break;
        }
        ver += 1;
        spec = rs_spec(ver, Ecc::M).unwrap();
    }
    let (ec_len, g1_cnt, g1_data, g2_cnt, g2_data) = spec;
    let total_data = g1_cnt * g1_data + g2_cnt * g2_data;
    let mut bits = Vec::with_capacity(total_data * 8);
    let push_bits = |bits: &mut Vec<bool>, val: usize, n: usize| {
        for i in (0..n).rev() {
            bits.push(((val >> i) & 1) != 0);
        }
    };
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, payload.len(), if ver <= 9 { 8 } else { 16 });
    for &b in payload {
        push_bits(&mut bits, usize::from(b), 8);
    }
    let terminator = (total_data * 8 - bits.len()).min(4);
    push_bits(&mut bits, 0, terminator);
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data = Vec::with_capacity(total_data);
    for chunk in bits.chunks_exact(8) {
        let mut b = 0u8;
        for &bit in chunk {
            b = (b << 1) | u8::from(bit);
        }
        data.push(b);
    }
    let mut pad_idx = 0usize;
    while data.len() < total_data {
        data.push(if pad_idx % 2 == 0 { 0xec } else { 0x11 });
        pad_idx += 1;
    }
    let generator = rs_generator(ec_len);
    let mut blocks_data = Vec::new();
    let mut blocks_ec = Vec::new();
    let mut offset = 0usize;
    for b in 0..(g1_cnt + g2_cnt) {
        let dlen = if b < g1_cnt { g1_data } else { g2_data };
        let slice = &data[offset..offset + dlen];
        offset += dlen;
        blocks_ec.push(rs_encode(slice, &generator, ec_len));
        blocks_data.push(slice.to_vec());
    }
    let mut interleaved = Vec::new();
    for i in 0..g1_data.max(g2_data) {
        for block in &blocks_data {
            if let Some(&v) = block.get(i) {
                interleaved.push(v);
            }
        }
    }
    for i in 0..ec_len {
        for block in &blocks_ec {
            interleaved.push(block[i]);
        }
    }
    let dim = 17 + 4 * ver;
    let mut matrix = vec![false; dim * dim];
    let mut reserved = function_mask(ver, dim);
    let draw_finder = |mat: &mut [bool], r0: usize, c0: usize| {
        for dr in 0..7 {
            for dc in 0..7 {
                let border = dr == 0 || dr == 6 || dc == 0 || dc == 6;
                let center = (2..=4).contains(&dr) && (2..=4).contains(&dc);
                mat[(r0 + dr) * dim + c0 + dc] = border || center;
            }
        }
    };
    draw_finder(&mut matrix, 0, 0);
    draw_finder(&mut matrix, 0, dim - 7);
    draw_finder(&mut matrix, dim - 7, 0);
    for i in 8..(dim - 8) {
        matrix[6 * dim + i] = i % 2 == 0;
        matrix[i * dim + 6] = i % 2 == 0;
    }
    let pos = alignment_positions(ver);
    for &r in pos {
        for &c in pos {
            if (r == 6 && c == 6) || (r == 6 && c == dim - 7) || (r == dim - 7 && c == 6) {
                continue;
            }
            for dr in 0..5 {
                for dc in 0..5 {
                    let dark = dr == 0 || dr == 4 || dc == 0 || dc == 4 || (dr == 2 && dc == 2);
                    matrix[(r - 2 + dr) * dim + c - 2 + dc] = dark;
                }
            }
        }
    }
    matrix[(4 * ver + 9) * dim + 8] = true;
    reserved[(4 * ver + 9) * dim + 8] = true;
    // Mask 0 with ECC M -> format word index 0 (0x5412).
    let format: u16 = 0x5412;
    let coords1 = [
        (8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 7), (8, 8),
        (7, 8), (5, 8), (4, 8), (3, 8), (2, 8), (1, 8), (0, 8),
    ];
    for (i, &(r, c)) in coords1.iter().enumerate() {
        matrix[r * dim + c] = ((format >> i) & 1) != 0;
    }
    for i in 0..7 {
        matrix[(dim - 1 - i) * dim + 8] = ((format >> i) & 1) != 0;
    }
    for i in 0..8 {
        matrix[8 * dim + (dim - 8 + i)] = ((format >> (7 + i)) & 1) != 0;
    }
    let mut bit_idx = 0usize;
    let mut col = dim as isize - 1;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for i in 0..dim {
            let r = if upward { dim - 1 - i } else { i };
            for off in 0..2 {
                let c = (col - off) as usize;
                if reserved[r * dim + c] {
                    continue;
                }
                let bit = if bit_idx / 8 < interleaved.len() {
                    ((interleaved[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1) != 0
                } else {
                    false
                };
                matrix[r * dim + c] = bit ^ mask_bit(0, r, c);
                bit_idx += 1;
            }
        }
        upward = !upward;
        col -= 2;
    }
    (dim, matrix)
}

#[cfg(test)]
fn rs_generator(ec_len: usize) -> Vec<u8> {
    let mut g = vec![1u8];
    for i in 0..ec_len {
        let root = GF_TABLES.0[i];
        let mut next = vec![0u8; g.len() + 1];
        for (j, &c) in g.iter().enumerate() {
            next[j] ^= c;
            next[j + 1] ^= gf_mul(c, root);
        }
        g = next;
    }
    g
}

#[cfg(test)]
fn rs_encode(data: &[u8], generator: &[u8], ec_len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; data.len() + ec_len];
    buf[..data.len()].copy_from_slice(data);
    for i in 0..data.len() {
        let coef = buf[i];
        if coef != 0 {
            for (j, &g) in generator.iter().enumerate() {
                buf[i + j] ^= gf_mul(g, coef);
            }
        }
    }
    buf[data.len()..].to_vec()
}
