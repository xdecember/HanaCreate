//! A GPU that refuses the work it is sent and says nothing of it, as the iPad's does once the app is
//! in the background: a save then keeps the last save's files and says that it failed, and once the
//! GPU works again the next one keeps all of it. (It wrote what the buffers read back happened to
//! hold, clear or another layer's pixels, over the layers' files.) And a save's files are on the
//! disk before they take the last one's place.

use crate::tests::settled;
use crate::{CanvasSession, PenSample, PointerKind};
use procraft_engine::view::View;
use procraft_gpu::Gpu;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn session(gpu: &Gpu) -> Arc<CanvasSession> {
    let s = CanvasSession::new(600, 400);
    {
        let mut st = s.shared.lock();
        st.window_size = (600, 400);
        st.view = Some(View::fit((600, 400), (600, 400)));
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    s.set_color(0.8, 0.1, 0.1);
    s
}

fn stroke(s: &CanvasSession, y: f32) {
    let at = |i: u32| PenSample {
        x: 60.0 + 12.0 * i as f32,
        y,
        pressure: 0.8,
        tilt: 0.0,
        orientation: 0.0,
        time_ms: f64::from(y as u32 * 100 + i * 8),
        roll: 0.0,
    };
    s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
    s.stroke_add((1..40).map(at).collect());
    s.stroke_end(vec![at(40)]);
}

/// The current layer's pixels.
fn painted(s: &CanvasSession) -> Vec<u8> {
    let mut st = s.shared.lock();
    let id = st.doc.current();
    st.layer_pixels(id).unwrap()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-refused-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The document, the layers and the thumbnail in `dir`, by name.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    [dir.to_path_buf(), dir.join("layers")]
        .iter()
        .flat_map(|d| std::fs::read_dir(d).unwrap().flatten())
        .filter(|e| e.path().is_file())
        .map(|e| (e.path(), std::fs::read(e.path()).unwrap()))
        .collect()
}

/// The current layer of the artwork in `dir`, opened anew on `gpu`.
fn reopened(gpu: &Gpu, dir: &Path) -> Vec<u8> {
    let s = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
    {
        let mut st = s.shared.lock();
        st.gpu = Some(gpu.clone());
        st.ensure_canvas();
    }
    painted(&s)
}

#[test]
fn a_save_on_a_gpu_that_refuses_work_keeps_the_last_save_and_the_next_keeps_all() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let s = session(&gpu);
    let dir = folder("save");
    let to = dir.to_string_lossy().into_owned();
    stroke(&s, 100.0);
    settled(&s);
    s.save(to.clone()).unwrap();
    let kept = files(&dir);
    assert!(kept.len() >= 2, "{:?}", kept.keys());

    // a stroke more, on the GPU already, and one whose end the save would lay
    stroke(&s, 200.0);
    settled(&s);
    stroke(&s, 300.0);
    gpu.refuse_work(true);
    let refused = s.save(to.clone());
    let after = files(&dir);
    gpu.refuse_work(false);
    assert!(refused.is_err(), "a save the GPU gave nothing for says it failed");
    assert!(after == kept, "the last save's files stay as they were");

    s.save(to).unwrap();
    let now = painted(&s);
    let row = |y: usize| now[y * 600 * 4..(y + 1) * 600 * 4].iter().any(|&b| b > 0);
    assert!([100, 200, 300].into_iter().all(row), "every stroke is still there");
    assert!(reopened(&gpu, &dir) == now, "and saved once the GPU works again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The autosave, which asks nothing first: what its reads give back is refused by itself.
#[test]
fn an_autosave_on_a_gpu_that_refuses_work_keeps_the_last_save() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let s = session(&gpu);
    let dir = folder("autosave");
    let to = dir.to_string_lossy().into_owned();
    stroke(&s, 100.0);
    settled(&s);
    s.save(to.clone()).unwrap();
    let kept = files(&dir);
    stroke(&s, 200.0);
    settled(&s);
    gpu.refuse_work(true);
    let refused = s.save_if_idle(to.clone());
    let after = files(&dir);
    gpu.refuse_work(false);
    assert!(refused.is_err(), "{:?}", refused.ok());
    assert!(after == kept, "the last save's files stay as they were");
    assert!(s.save_if_idle(to).unwrap());
    assert!(reopened(&gpu, &dir) == painted(&s));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_saves_files_are_flushed_before_they_take_their_place() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let s = session(&gpu);
    let dir = folder("flush");
    stroke(&s, 100.0);
    settled(&s);
    crate::storage::FLUSHED.with_borrow_mut(Vec::clear);
    s.save(dir.to_string_lossy().into_owned()).unwrap();
    let flushed = crate::storage::FLUSHED.with_borrow(|files| files.clone());
    // (each under the name it is written beside its place with, none of which is left)
    let named = |what: &str| flushed.iter().any(|p| p.file_name().unwrap().to_string_lossy().starts_with(what));
    assert!(named("artwork.json.") && flushed.iter().any(|p| p.starts_with(dir.join("layers"))), "{flushed:?}");
    assert!(flushed.iter().all(|p| p.starts_with(&dir) && !p.exists()), "{flushed:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
