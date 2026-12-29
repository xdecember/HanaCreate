//! Plugins' layers laid beside the canvas, adapted to this tree: a transform of a vector layer
//! keeps its turned picture and its items are laid again beside the canvas; layer changes do not
//! wait for them; saving saves the layer rough and opening lays it once shown.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use procraft_engine::document::LayerId;
use procraft_engine::view::View;
use procraft_gpu::Gpu;

use crate::{CanvasSession, PointerKind};

const VECTOR_ID: &str = "io.github.artcraftandroid.vector-layers";
const VECTOR_KIND: &str = "io.github.artcraftandroid.vector-layers.vector";
const SIDE: u32 = 256;

struct Drawing {
    s: Arc<CanvasSession>,
    _plugins: Arc<crate::Plugins>,
    dir: String,
    layer: u64,
    render: Option<crate::tests::LoopRunning>,
}

impl Drawing {
    /// `n` short strokes on a vector layer, no frame drawn yet.
    fn new(brush: &str, n: usize, name: &str) -> Option<Drawing> {
        let gpu = Gpu::headless().ok()?;
        let s = CanvasSession::new(SIDE, SIDE);
        {
            let mut st = s.shared.lock();
            st.window_size = (SIDE, SIDE);
            st.view = Some(View::fit((SIDE, SIDE), (SIDE, SIDE)));
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        let dir = std::env::temp_dir().join(format!("procraft-beside-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dir = dir.to_string_lossy().into_owned();
        let plugins = crate::Plugins::with_store(dir.clone());
        let (_, file) = crate::bundled::BUNDLED.iter().find(|(folder, _)| *folder == "vector-layers").unwrap();
        assert_eq!(plugins.install(file.to_vec()), None);
        assert!(plugins.set_on(VECTOR_ID.to_owned(), true));
        s.use_plugins(Arc::clone(&plugins));
        let (set, index) = {
            let st = s.shared.lock();
            st.library
                .iter()
                .enumerate()
                .find_map(|(i, e)| Some((i as u32, e.brushes.iter().position(|b| b.name == brush)? as u32)))
                .unwrap_or_else(|| panic!("no brush {brush}"))
        };
        assert!(s.select_brush(set, index));
        let layer = s.add_plugin_layer(VECTOR_KIND.to_owned());
        let d = Drawing { s, _plugins: plugins, dir, layer, render: None };
        for k in 0..n {
            d.stroke(k, n);
        }
        Some(d)
    }

    /// The `k`th of `n` strokes over the layer.
    fn stroke(&self, k: usize, n: usize) {
        let w = SIDE as f32;
        let h = SIDE as f32;
        let (column, row) = ((k % 4) as f32, (k / 4) as f32 / n.div_ceil(4) as f32);
        let (x, y) = (w * (0.15 + 0.18 * column), h * (0.25 + 0.45 * row));
        let at = |i: usize| {
            let t = i as f32 / 20.0;
            crate::tests::sample(x + w * 0.12 * t, y + h * 0.02 * (t * 5.0).sin(), i as f64 * 8.0)
        };
        self.s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
        self.s.stroke_add((1..20).map(at).collect());
        self.s.stroke_end(vec![at(20)]);
    }

    /// Draws a frame so frames count as drawn, then stops the loop: what is laid beside stays
    /// waiting for a test to lay it when it says.
    fn shown(&mut self) {
        let running = crate::tests::run_loop(&self.s, crate::tests::READY);
        crate::tests::settled(&self.s);
        drop(running);
    }

    /// The layer moved, scaled and turned.
    fn transformed(&self, degrees: f32) {
        assert!(self.s.transform_begin().is_some());
        self.s.transform_nudge(23.0, -17.0);
        self.s.transform_set_angle(degrees);
        self.s.transform_end(true);
    }

    /// Lays all that is rough now.
    fn laid(&self) {
        while self.s.shared.lock().laid_beside.waiting() {
            let mut st = self.s.shared.lock();
            if !st.lay_beside_for(Duration::MAX) {
                break;
            }
        }
    }

    fn pixels(&self) -> Vec<u8> {
        self.s.shared.lock().layer_pixels(LayerId(self.layer)).unwrap()
    }

    fn waiting(&self) -> bool {
        self.s.shared.lock().laid_beside.waiting()
    }
}

impl Drop for Drawing {
    fn drop(&mut self) {
        self.render.take();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn as_laid(got: &[u8], want: &[u8], what: &str) {
    let (mut apart, mut most) = (0usize, 0u8);
    for (p, q) in got.chunks(4).zip(want.chunks(4)) {
        if p != q {
            apart += 1;
            most = p.iter().zip(q).map(|(a, b)| a.abs_diff(*b)).fold(most, u8::max);
        }
    }
    let inked = want.chunks(4).filter(|p| p[3] > 0).count();
    assert!(
        got.len() == want.len() && most <= 1 && apart * 10_000 <= inked.max(1),
        "{what}: {apart} pixels apart by {most}"
    );
}

/// A transformed vector layer is laid beside the canvas and comes out as laying it at once does.
#[test]
fn a_transform_of_a_vector_layer_is_laid_beside_as_laid_at_once() {
    let Some(whole) = Drawing::new("Dunlin", 8, "whole") else { return eprintln!("skipped: no GPU") };
    let first = whole.pixels();
    whole.s.shared.lock().laid_beside.off = true;
    whole.transformed(20.0);
    let once = whole.pixels();
    assert!(first != once, "it moved");
    drop(whole);

    let mut d = Drawing::new("Dunlin", 8, "beside").unwrap();
    d.shown();
    d.transformed(20.0);
    {
        let st = d.s.shared.lock();
        assert!(st.laid_beside.waiting(), "still being laid");
        assert!(st.laid_beside.is_rough(LayerId(d.layer)), "rough");
    }
    d.laid();
    {
        let st = d.s.shared.lock();
        assert!(!st.laid_beside.waiting() && !st.laid_beside.is_rough(LayerId(d.layer)));
    }
    as_laid(&d.pixels(), &once, "laid beside");
}

/// Choosing, hiding, renaming and adding layers while a turned layer is still being laid does not
/// wait for it (8f189a7d).
#[test]
fn layer_changes_leave_a_turned_layer_to_be_laid_beside() {
    let Some(mut d) = Drawing::new("Dunlin", 8, "chosen") else { return eprintln!("skipped: no GPU") };
    let other = d.s.add_layer();
    assert!(d.s.select_layer(d.layer));
    d.shown();
    d.transformed(20.0);
    assert!(d.waiting());
    assert!(d.s.select_layer(other));
    assert!(d.s.set_layer_visible(d.layer, false) && d.s.set_layer_visible(d.layer, true));
    assert!(d.s.rename_layer(other, "Colour".to_owned()));
    d.s.add_layer();
    assert!(d.waiting(), "the app's thread laid it");
    d.laid();
    assert!(!d.waiting());
}

/// Rasterized, a turned layer is laid first: it has no items to lay after.
#[test]
fn a_turned_layer_rasterized_is_laid_first() {
    let Some(whole) = Drawing::new("Dunlin", 8, "raster-once") else { return eprintln!("skipped: no GPU") };
    whole.s.shared.lock().laid_beside.off = true;
    whole.transformed(20.0);
    let once = whole.pixels();
    drop(whole);

    let mut d = Drawing::new("Dunlin", 8, "raster").unwrap();
    d.shown();
    d.transformed(20.0);
    assert!(d.waiting(), "still being laid");
    assert!(d.s.rasterize_layer(d.layer));
    assert!(!d.waiting(), "left as turned");
    as_laid(&d.pixels(), &once, "rasterized");
}

/// A turned layer deleted before it was laid, and brought back, is laid then.
#[test]
fn a_turned_layer_deleted_and_brought_back_is_laid() {
    let Some(whole) = Drawing::new("Dunlin", 8, "deleted-once") else { return eprintln!("skipped: no GPU") };
    whole.s.shared.lock().laid_beside.off = true;
    whole.transformed(20.0);
    let once = whole.pixels();
    drop(whole);

    let mut d = Drawing::new("Dunlin", 8, "deleted").unwrap();
    d.shown();
    d.transformed(20.0);
    assert!(d.waiting());
    assert!(d.s.delete_layer(d.layer));
    assert!(!d.s.shared.lock().lays_left(), "a layer that isn't there can't be laid");
    assert!(d.s.undo().is_some());
    d.laid();
    as_laid(&d.pixels(), &once, "brought back");
}

/// Saved with a transform open on the turned layer, the layer is saved as it shows and the file
/// says it is rough; opened and shown, it is laid once (27d44628).
#[test]
fn a_layer_saved_as_turned_is_laid_once_shown() {
    let Some(whole) = Drawing::new("Dunlin", 8, "saved-once") else { return eprintln!("skipped: no GPU") };
    whole.s.shared.lock().laid_beside.off = true;
    whole.transformed(20.0);
    let once = whole.pixels();
    drop(whole);

    let mut d = Drawing::new("Dunlin", 8, "saved").unwrap();
    d.shown();
    d.transformed(20.0);
    assert!(d.waiting());
    // a second transform open on the layer holds it rough through the save
    assert!(d.s.transform_begin().is_some());
    d.s.transform_nudge(10.0, 5.0);
    let path = format!("{}/art", d.dir);
    let started = std::time::Instant::now();
    d.s.save(path.clone()).unwrap();
    assert!(started.elapsed() < Duration::from_secs(2), "the save waited for the laying");
    let saved = std::fs::read_to_string(format!("{path}/artwork.json")).unwrap();
    assert!(saved.contains("\"rough\""), "the file says it is rough: {saved}");
    let opened = CanvasSession::open(path).unwrap();
    {
        let st = opened.shared.lock();
        assert!(st.laid_beside.is_rough(LayerId(d.layer)), "opened rough");
        assert!(!st.laid_beside.waiting() || !st.lays_left(), "held until shown");
    }
    assert!(opened.prepare_offscreen());
    {
        let st = opened.shared.lock();
        assert!(!st.laid_beside.waiting() && !st.laid_beside.is_rough(LayerId(d.layer)), "laid once shown");
    }
    let got = opened.shared.lock().layer_pixels(LayerId(d.layer)).unwrap();
    as_laid(&got, &once, "opened and laid");
    drop(opened);
}

/// While a save makes way for the pen, frames lay nothing beside the canvas (194865ab).
#[test]
fn a_save_making_way_stops_the_frames_laying_beside() {
    let Some(mut d) = Drawing::new("Dunlin", 8, "way") else { return eprintln!("skipped: no GPU") };
    d.shown();
    let way = d.s.shared.beside_makes_way();
    d.s.shared.lock().laid_beside.set_rough(LayerId(d.layer), true);
    let mut st = d.s.shared.lock();
    st.lay_beside();
    assert!(st.laid_beside.waiting(), "laid while a save made way");
    drop(st);
    drop(way);
    // let go: frames may lay it again (or a caller lays it now)
    d.laid();
    assert!(!d.waiting());
}

/// On a device lost, laying beside ends at once and the layer still waits to be laid.
#[test]
fn a_lost_device_ends_the_laying_and_leaves_the_layer_rough() {
    let Some(d) = Drawing::new("Dunlin", 4, "lost") else { return eprintln!("skipped: no GPU") };
    d.s.shared.lock().laid_beside.set_rough(LayerId(d.layer), true);
    let gpu = d.s.shared.lock().gpu.clone().unwrap();
    gpu.device.destroy();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gpu.wait()));
    assert!(gpu.is_lost());
    let t = std::time::Instant::now();
    let _ = d.s.shared.lay_beside_with(|| Ok::<_, std::convert::Infallible>(d.s.shared.lock()));
    assert!(d.s.shared.lock().laid_beside.waiting(), "taken as laid on a lost device");
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}
