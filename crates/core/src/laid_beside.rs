//! Plugins' layers laid again beside the canvas. A transform of a plugin's layer moves its items,
//! which are then laid again exactly: hundreds of strokes, seconds of a phone's GPU, once all of it
//! on the app's thread with the canvas held. Now the layer keeps the picture the transform showed
//! (its pixels turned, a step to undo at once), and its items are laid on a canvas of their own, a
//! share a frame, while the canvas draws and takes input; once all are laid their pixels take the
//! place of the turned ones, with no step of their own. Till then the layer is rough: anything that
//! needs its pixels as its items lay them (an export, a merge, a copy) has them laid first
//! ([`State::finish_beside`]). A stroke added meanwhile is laid after the rest; items laid already
//! that change, by a transform, an undo or a redo, begin it anew. A layer a transform is open on, or
//! the pen, stays rough till that is over: a transform cancelled puts back the pixels it began with.
//! A save waits for none of it: the layer is saved as it shows, and the artwork's file says it is
//! rough, so that it is laid once opened.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use procraft_engine::brush::Brush;
use procraft_engine::document::{Document, LayerId};
use procraft_engine::geom::Affine;
use procraft_engine::transform::Quad;
use procraft_engine::warp::Mesh;
use procraft_gpu::{Canvas, Resample};

use crate::State;
use crate::plugin_layers::{Item, LaidItem, item_keys};

/// How long a frame goes on handing over items and laying shares of them (one at least).
const SLICE: Duration = Duration::from_millis(6);
/// The most of the GPU's time a frame's shares of items laid come to together, ms (one share at
/// least, whatever it takes).
const SLICE_GPU_MS: f64 = 50.0;

/// The most pieces a share laid within a frame sends (see [`Canvas::set_share_sends`]).
pub(crate) const SHARE_SENDS: u64 = 8;

/// How long a transform's box stands still before the frames lay a layer it isn't on: while it
/// moves, the GPU is the box's.
const STILL: Duration = Duration::from_millis(150);

/// What a frame's shares of items laid may still take of the GPU (see [`SLICE_GPU_MS`]).
#[derive(Default)]
pub(crate) struct GpuShare {
    spent: f64,
}

impl GpuShare {
    /// Whether the frame, its slice of `slice`, may lay another share after the one just laid, as
    /// heavy as that (`last_ms`): not where the GPU hasn't been seen at such work yet, nor where the
    /// queue is `filling`. Always in a slice of a second or more: all is wanted at once.
    pub(crate) fn another(&mut self, last_ms: Option<f64>, filling: bool, slice: Duration) -> bool {
        self.spent += last_ms.unwrap_or(0.0);
        slice >= Duration::from_secs(1) || !filling && last_ms.is_some_and(|ms| self.spent + ms <= SLICE_GPU_MS)
    }
}

/// A canvas, the document it was made for with it; none where it couldn't be made.
type Made = Option<(Box<Canvas>, Document)>;

/// A plugin's layer being laid beside the canvas: what of, where, and how far along it is.
struct Making {
    layer: LayerId,
    /// The layer's data the items are of (see [`State::still_of`]).
    data: Arc<Vec<u8>>,
    /// A canvas of the artwork's size with one layer, and its document (an empty one's till then);
    /// `coming` while it is being made, on a thread of its own.
    canvas: Option<Box<Canvas>>,
    coming: Option<Receiver<Made>>,
    doc: Document,
    onto: LayerId,
    items: Vec<Item>,
    keys: Vec<u64>,
    laid: Vec<LaidItem>,
    brushes: Vec<(Arc<Vec<u8>>, Brush)>,
    /// The item last handed over was drawn within a selection, still set.
    clipped: bool,
}

impl Making {
    /// Takes the canvas being made for it, if any is (`wait`: waited for), ready for its first item:
    /// whether it has one now; none if it couldn't be made.
    fn has_canvas(&mut self, wait: bool) -> Option<bool> {
        let Some(coming) = self.coming.as_ref() else { return Some(self.canvas.is_some()) };
        let made = if wait {
            coming.recv().ok()
        } else {
            match coming.try_recv() {
                Err(TryRecvError::Empty) => return Some(false),
                made => made.ok(),
            }
        };
        let (mut canvas, doc) = made.flatten()?;
        canvas.set_record_most(SLICE);
        canvas.set_share_sends(SHARE_SENDS);
        // (no step kept for each item)
        canvas.hold_layer_quietly(self.onto);
        canvas.wipe_layer(self.onto);
        (self.canvas, self.doc, self.coming) = (Some(canvas), doc, None);
        Some(true)
    }
}

/// Which layers are rough, and the one being laid.
#[derive(Default)]
pub(crate) struct LaidBeside {
    rough: HashSet<LayerId>,
    making: Option<Making>,
    /// The canvas step a transform's end made of the turned picture, for its items' change to go with.
    pub(crate) turned: Option<u64>,
    /// Whether the layer was rough before the change its step is noted for next.
    pub(crate) rough_before: Option<bool>,
    /// Laid at once as a transform ends, as it was: for tests comparing the two.
    #[cfg(test)]
    pub(crate) off: bool,
    /// A share was laid on a canvas beside the artwork's since the last frame.
    pub(crate) sent: bool,
    /// Where the open transform's box was at the last frame, and since when.
    box_at: Option<((Quad, Option<Mesh>), Instant)>,
    /// A save long overdue keeps the pen waiting: the frames lay nothing meanwhile, which its reads
    /// would wait their turn behind.
    makes_way: bool,
    /// A layer was laid since the autosave was last told so.
    pub(crate) to_save: bool,
    /// How many layers were laid so: as many of the session's edits (`State::revision`) are these,
    /// to be saved, but no change of what the artwork holds.
    pub(crate) made: u64,
}

impl LaidBeside {
    /// Whether `layer`'s pixels aren't yet as its items lay them (or, of a layer deleted since, those
    /// the step that brings it back has).
    pub(crate) fn is_rough(&self, layer: LayerId) -> bool {
        self.rough.contains(&layer)
    }

    /// `layer`'s pixels are rough from now on, or not: then what was being laid of it is left.
    pub(crate) fn set_rough(&mut self, layer: LayerId, rough: bool) {
        if rough {
            self.rough.insert(layer);
        } else {
            self.rough.remove(&layer);
        }
        if !rough && self.making.as_ref().is_some_and(|m| m.layer == layer) {
            self.making = None;
        }
    }

    /// The items laid of those of the layer being laid, and whether its canvas has work left: for
    /// tests.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn progress(&self) -> Option<(usize, usize, bool)> {
        let m = self.making.as_ref()?;
        let left = m.canvas.as_deref().is_some_and(|c| c.lays_over_frames() || c.busy());
        Some((m.laid.len(), m.items.len(), left))
    }

    /// The rough layers, for the artwork's file to say.
    pub(crate) fn rough_layers(&self) -> Vec<LayerId> {
        let mut layers: Vec<LayerId> = self.rough.iter().copied().collect();
        layers.sort_unstable();
        layers
    }

    /// Whether any layer is rough.
    pub(crate) fn waiting(&self) -> bool {
        !self.rough.is_empty()
    }
}

impl State {
    /// Whether a transform's items are laid beside the canvas: only with frames drawn to lay them.
    pub(crate) fn lays_beside(&self) -> bool {
        #[cfg(test)]
        if self.laid_beside.off {
            return false;
        }
        self.frames_drawn() && self.gpu.is_some()
    }

    /// Whether an open transform or the pen is on `layer`, whose pixels are then not to change under it.
    fn held_by_tool(&self, layer: LayerId) -> bool {
        let turning = self.transform.is_some() && self.transform_items.as_ref().is_some_and(|(on, ..)| *on == layer);
        let drawing = (self.stroke.is_some() || self.shape.is_some()) && self.doc.current() == layer;
        turning || drawing || self.recording.as_ref().is_some_and(|r| r.layer == layer)
    }

    /// Whether `layer`, a rough one, can be laid now: there, its plugin on, no tool on it.
    fn can_be_laid(&self, layer: LayerId) -> bool {
        let plugin = self.doc.layer(layer).and_then(|l| l.plugin.as_ref());
        plugin.is_some_and(|p| p.data.is_some()) && !self.plugin_layer_off(layer) && !self.held_by_tool(layer)
    }

    /// Whether any rough layer can be laid now.
    pub(crate) fn lays_left(&self) -> bool {
        self.laid_beside.rough.iter().any(|id| self.can_be_laid(*id))
    }

    /// Whether the open transform's box moved in the last [`STILL`].
    fn box_moves(&mut self) -> bool {
        let Some(at) = self.transform.as_ref().map(|t| (t.placed(), t.warp())) else {
            self.laid_beside.box_at = None;
            return false;
        };
        match &self.laid_beside.box_at {
            Some((was, since)) if *was == at => since.elapsed() < STILL,
            _ => {
                self.laid_beside.box_at = Some((at, Instant::now()));
                true
            }
        }
    }

    /// A frame's share of laying the rough layers again, unless the pen, a shape or an adjustment is
    /// under way, or a transform's box moves (they come first; the frames go on with it after).
    pub(crate) fn lay_beside(&mut self) {
        if !self.laid_beside.waiting() || self.laid_beside.makes_way {
            return;
        }
        let box_moves = self.box_moves();
        let under_way = self.stroke.is_some()
            || self.recording.is_some()
            || self.shape.is_some()
            || box_moves
            || self.adjusting
            || self.canvas.as_deref().is_none_or(|c| c.lays_over_frames() || c.busy());
        if !under_way && self.gpu_idle_beside() {
            self.lay_beside_for(SLICE);
        }
        // (with the pen down its samples ask for frames, and its end for one more)
        self.needs_frame |= self.stroke.is_none() && self.lays_left();
    }

    /// Whether the GPU is ready for a frame about to lay a share beside. Local canvases do not track
    /// the queue's idle time, so a share is laid without waiting for it.
    pub(crate) fn gpu_idle_beside(&mut self) -> bool {
        true
    }

    /// All that is rough laid now (but a layer a tool is on): what comes next reads the layers as
    /// their items lay them.
    pub(crate) fn finish_beside(&mut self) {
        while self.laid_beside.waiting() && self.lay_beside_for(Duration::MAX) {}
    }

    /// `making`, if what it laid is still of its layer: its data unchanged, or changed in what comes
    /// after the items laid already only (a stroke added), which it then goes on to. Begun anew at
    /// each stroke, a layer drawn on and on was never all laid.
    fn still_of(&self, mut making: Making) -> Option<Making> {
        let layer = making.layer;
        if !self.laid_beside.is_rough(layer) {
            return None;
        }
        let data = self.doc.layer(layer)?.plugin.as_ref()?.data.clone()?;
        if !Arc::ptr_eq(&data, &making.data) {
            let items = self.layer_items(layer)?;
            let keys = item_keys(&items);
            let laid = making.laid.iter().map(|l| l.key);
            if keys.len() < making.laid.len() || laid.zip(&keys).any(|(laid, key)| laid != *key) {
                return None;
            }
            (making.data, making.items, making.keys) = (data, items, keys);
        }
        Some(making)
    }

    /// Lays the rough layers for `slice` (a share at least), those that can be now: whether more is
    /// left. Nothing on a device lost: they stay rough.
    pub(crate) fn lay_beside_for(&mut self, slice: Duration) -> bool {
        let Some(gpu) = self.gpu.clone().filter(|gpu| !gpu.is_lost()) else { return false };
        // (nor before the canvas is there, the opened layers on it)
        if self.canvas.is_none() || !self.lays_left() {
            return false;
        }
        // (what is being laid of a layer a tool is on now makes way for another layer's)
        let making = self.laid_beside.making.take().filter(|m| self.can_be_laid(m.layer));
        let making = making.and_then(|m| self.still_of(m));
        let free = self.laid_beside.rough.iter().copied().filter(|id| self.can_be_laid(*id)).min();
        let Some(layer) = making.as_ref().map(|m| m.layer).or(free) else { return false };
        let making = making.or_else(|| self.begin_beside(layer)).and_then(|mut making| {
            let ready = making.has_canvas(slice == Duration::MAX)?;
            Some((making, ready))
        });
        let Some((mut making, ready)) = making else {
            // it can't be (no memory for its canvas): it stays as it shows
            log::warn!(
                "a plugin's layer couldn't be laid again beside the canvas: it stays as the transform showed it"
            );
            self.laid_beside.rough.remove(&layer);
            return self.lays_left();
        };
        if !ready {
            self.laid_beside.making = Some(making);
            return true;
        }
        let started = Instant::now();
        let mut share = GpuShare::default();
        loop {
            let Some(canvas) = making.canvas.as_mut() else { return false };
            if canvas.lays_over_frames() || canvas.busy() {
                canvas.render_share(&gpu, &mut making.doc);
                self.laid_beside.sent = true;
                if !share.another(canvas.last_ms(), false, slice) {
                    break;
                }
            } else if std::mem::take(&mut making.clipped) {
                canvas.set_selection(&gpu, None);
                continue;
            } else if making.laid.len() < making.items.len() {
                self.lay_next_beside(&mut making);
                continue;
            } else {
                self.take_beside(making);
                return self.lays_left();
            }
            if started.elapsed() >= slice {
                break;
            }
        }
        self.laid_beside.making = Some(making);
        true
    }

    /// Begins laying `layer` beside the canvas. The sharp picture's canvas goes first: one such
    /// canvas at a time takes the GPU's memory. None if it can't be.
    fn begin_beside(&mut self, layer: LayerId) -> Option<Making> {
        let gpu = self.gpu.clone()?;
        let data = self.doc.layer(layer)?.plugin.as_ref()?.data.clone()?;
        let items = self.layer_items(layer)?;
        self.drop_sharp(true);
        let doc = Document::new(self.doc.width(), self.doc.height());
        let onto = doc.current();
        let (made, coming) = channel();
        let make = move || {
            let canvas = match Canvas::new(&gpu, &doc) {
                Ok(canvas) => Some((Box::new(canvas), doc)),
                Err(e) => {
                    log::warn!("the canvas to lay a plugin's layer on: {e}");
                    None
                }
            };
            // (nobody waits for it once the layer was changed or left meanwhile)
            let _ = made.send(canvas);
        };
        std::thread::Builder::new().name("procraft-beside".to_owned()).spawn(make).ok()?;
        let keys = item_keys(&items);
        let laid = Vec::with_capacity(items.len());
        Some(Making {
            layer,
            data,
            canvas: None,
            coming: Some(coming),
            doc: Document::new(1, 1),
            onto,
            items,
            keys,
            laid,
            brushes: Vec::new(),
            clipped: false,
        })
    }

    /// Hands the next of `making`'s items over to its canvas, within the selection it was drawn in.
    fn lay_next_beside(&mut self, making: &mut Making) {
        let at = making.laid.len();
        let (Some(item), Some(&key)) = (making.items.get(at), making.keys.get(at)) else { return };
        if let (Some(clip), Some(canvas), Some(gpu)) = (&item.clip, making.canvas.as_mut(), self.gpu.as_ref()) {
            let mask = clip.mask(making.doc.width(), making.doc.height(), item.transform);
            canvas.set_selection(gpu, Some(&mask.data));
            making.clipped = true;
        }
        // (its canvas lent to the session, as the sharp picture's is)
        std::mem::swap(&mut self.canvas, &mut making.canvas);
        let (bounds, in_place) = self.lay_item(making.onto, item, &mut making.brushes);
        std::mem::swap(&mut self.canvas, &mut making.canvas);
        making.laid.push(LaidItem { key, bounds, in_place });
    }

    /// What `making` laid takes the place of its layer's pixels, with no step of its own.
    fn take_beside(&mut self, making: Making) {
        let Making { layer, canvas, mut doc, onto, laid, .. } = making;
        self.laid_beside.rough.remove(&layer);
        let (Some(mut beside), Some(gpu)) = (canvas, self.gpu.clone()) else { return };
        let size = beside.size();
        if let (Some(view), Some(canvas)) = (beside.layer_to_read(&gpu, &mut doc, onto), self.canvas.as_mut()) {
            canvas.redraw_from(layer, view, size, Affine::IDENTITY, Resample::Nearest);
        }
        self.flush();
        self.set_laid(layer, Arc::new(laid));
        self.laid_beside.made += 1;
        self.laid_beside.to_save = true;
        self.revision += 1;
        self.needs_frame = true;
    }
}

/// While it is held, the frames lay nothing beside the canvas (see [`crate::Shared::beside_makes_way`]).
/// Not to be let go under the canvas's lock.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct MadeWay<'a>(&'a crate::Shared);

impl Drop for MadeWay<'_> {
    fn drop(&mut self) {
        let mut st = self.0.lock();
        st.laid_beside.makes_way = false;
        if st.laid_beside.waiting() {
            self.0.frame(&mut st);
        }
    }
}

impl crate::Shared {
    /// The frames lay nothing beside the canvas till what this gives is let go: for a save the pen
    /// waits for, the GPU its own.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn beside_makes_way(&self) -> MadeWay<'_> {
        self.lock().laid_beside.makes_way = true;
        MadeWay(self)
    }

    /// Plugins' layers still being laid again beside the canvas laid (but one a tool is on, which
    /// stays rough: see `laid_beside.rs`), a share at a time, the lock (taken by `lock`, which may
    /// fail) let go while the GPU gets through each. Not on a device lost.
    pub(crate) fn lay_beside_with<'s, E>(
        &'s self,
        lock: impl Fn() -> Result<parking_lot::MutexGuard<'s, State>, E>,
    ) -> Result<(), E> {
        // each share lays part of an item at least, so this ends well before the bound
        for _ in 0..100_000 {
            let mut guard = lock()?;
            guard.laid_beside.sent = false;
            if !guard.lay_beside_for(Duration::ZERO) {
                // (a layer laid whole again is something to save, though nothing else changed)
                if std::mem::take(&mut guard.laid_beside.to_save) {
                    self.nudge.nudge();
                }
                return Ok(());
            }
            let sent = std::mem::take(&mut guard.laid_beside.sent);
            let gpu = guard.gpu.clone();
            parking_lot::MutexGuard::unlock_fair(guard);
            if sent {
                if let Some(gpu) = gpu {
                    let _ = gpu.wait();
                }
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        log::warn!("plugins' layers beside the canvas: never all laid");
        Ok(())
    }

    /// The layers an artwork was saved rough with laid, its canvas just made for a picture of it (an
    /// export from the gallery, a package, Preview), unless `stop` says it is wanted no more. Opened so
    /// it has no plugins of its own: those the app has are lent to it for this.
    pub(crate) fn lay_opened(&self, stop: &dyn Fn() -> bool) {
        let lent = {
            let mut st = self.lock();
            let rough = st.laid_beside.rough_layers();
            let kinds: Vec<String> =
                rough.iter().filter_map(|id| Some(st.doc.layer(*id)?.plugin.as_ref()?.kind.clone())).collect();
            if kinds.is_empty() {
                return;
            }
            let lent = if st.hooks.is_none() { crate::plugins::hooks_for_layers(&kinds) } else { None };
            if lent.is_some() {
                st.hooks.clone_from(&lent);
            }
            lent.is_some()
        };
        let _ = self.lay_beside_with(|| if stop() { Err(()) } else { Ok(self.lock()) });
        let mut st = self.lock();
        if lent {
            st.hooks = None;
        }
        if st.laid_beside.waiting() && !stop() {
            log::warn!("a layer is shown as a transform turned it: its plugin isn't on");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GpuShare, SLICE};
    use std::time::Duration;

    /// A frame's shares end before they come to more of the GPU than its budget, at the first where
    /// the GPU hasn't been seen at such work, and before the queue fills; not in a slice for all.
    #[test]
    fn a_frame_s_shares_keep_within_its_share_of_the_gpu() {
        let laid = |ms: Option<f64>, full: bool, slice: Duration| {
            let mut share = GpuShare::default();
            (1..100).find(|_| !share.another(ms, full, slice)).unwrap_or(100)
        };
        assert_eq!(laid(Some(20.0), false, SLICE), 2);
        assert_eq!(laid(Some(150.0), false, SLICE), 1);
        assert_eq!(laid(None, false, SLICE), 1);
        assert_eq!(laid(Some(0.1), true, SLICE), 1);
        assert_eq!(laid(None, true, Duration::from_secs(60)), 100);
    }
}
