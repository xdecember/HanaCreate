//! Native `.hanacreate` packages: an artwork kept as a HanaCreate document, opened back.
//!
//! The package holds a generation a save, each a document over content-addressed tiles. Layer
//! pixels come from the canvas, which reads a layer as premultiplied RGBA8; the bridge stores them
//! straight, so a package read by anything else sees plain RGBA8.
//!
//! The native document graph is a subset of this app's layers. A filter layer and a plugin's layer
//! change how the artwork looks and would be lost, so an artwork holding one is refused rather than
//! written without it. Masks and clipping are kept.

use crate::{CanvasSession, MobileError};
use hanacreate_bridge::{self as bridge, Canvas as NativeCanvas, Paint, SavedLayer};
use hanacreate_document::BlendMode as NativeBlendMode;
use hanacreate_storage::{HistoryPolicy, Package, SaveOptions, save_atomic};
use procraft_engine::document::{BlendMode, Document, Layer, LayerId, LayerKind};
use procraft_gpu::{Canvas, Gpu};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// The blend modes' ids, as the engine numbers them (see `BlendMode::id`).
const BLEND_IDS: u32 = 64;

#[uniffi::export]
impl CanvasSession {
    /// Saves the artwork at `path` as a native `.hanacreate` package, keeping the newest
    /// `keep_recent` generations and every labeled one. Returns how many generations it holds.
    pub fn export_hanacreate(&self, path: String, keep_recent: u32) -> Result<u32, MobileError> {
        let (name, revision) = (self.name(), self.edits());
        let (canvas, layers) = self.native_layers()?;
        let packed = bridge::pack(canvas, &name, revision, &layers).map_err(|e| file_error("saving", e))?;
        let options = SaveOptions {
            saved_at_unix_ms: now_unix_ms(),
            label: None,
            reuse_existing: true,
            history: HistoryPolicy { keep_recent: Some(usize::try_from(keep_recent).unwrap_or(usize::MAX)) },
        };
        let report = save_atomic(Path::new(&path), &packed.document, &packed.objects, &options)
            .map_err(|e| file_error("saving", e))?;
        u32::try_from(report.snapshots).map_err(|_| file_error("saving", "more versions than can be counted"))
    }

    /// Opens the newest generation of the native `.hanacreate` package at `path`.
    #[uniffi::constructor]
    pub fn open_hanacreate(path: String) -> Result<Arc<CanvasSession>, MobileError> {
        let mut package = Package::open(Path::new(&path)).map_err(|e| file_error("opening the artwork", e))?;
        let document = package.current().map_err(|e| file_error("opening the artwork", e))?.document.clone();
        let saved = bridge::unpack(&document, &mut package).map_err(|e| file_error("opening the artwork", e))?;
        let (width, height) = document.extent.pixel_size().map_err(|e| file_error("opening the artwork", e))?;
        let mut next = 1u64;
        let mut pixels = Vec::new();
        let layers = open_layers(&saved, None, &mut next, &mut pixels);
        let mut kept = Document::from_layers(width, height, layers, LayerId(1));
        kept.dpi = native_dpi(&document);
        let session = CanvasSession::with_document(kept, document.title.clone(), pixels);
        // The artwork carries on from the revision the package saved: a save counts edits up from
        // there, so the next one appends a generation instead of being refused as going back.
        session.shared.lock().revision = document.revision;
        Ok(session)
    }

    /// Why this artwork can't be a HanaCreate artwork yet, as the app says it; none if it can.
    ///
    /// Answered without reading pixels, so the app can say so before it writes anything.
    pub fn own_format_refusal(&self) -> Option<String> {
        unsupported(&self.shared.lock().doc).map(|refused| match refused {
            MobileError::File { reason } => reason,
            other => other.to_string(),
        })
    }
}

impl CanvasSession {
    /// The artwork's layers and their pixels, as a native document holds them.
    fn native_layers(&self) -> Result<(NativeCanvas, Vec<SavedLayer>), MobileError> {
        let mut guard = self.shared.lock_finished();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let doc = st.doc.clone();
        if let Some(refused) = unsupported(&doc) {
            return Err(refused);
        }
        let (Some(canvas), Some(gpu)) = (st.canvas.as_ref(), st.gpu.as_ref()) else {
            return Err(file_error("reading the artwork", "the canvas is not shown yet"));
        };
        let layers = saved_layers(&doc, canvas, gpu, None)?;
        let canvas = NativeCanvas { width: doc.width(), height: doc.height(), dpi: legacy_dpi(&doc) };
        Ok((canvas, layers))
    }
}

/// Why `doc` can't be a HanaCreate artwork yet, naming the first layer in the way so the app can
/// point at it, and counting the rest.
fn unsupported(doc: &Document) -> Option<MobileError> {
    let mut in_the_way: Vec<(&str, &str)> = Vec::new();
    for layer in doc.layers() {
        let what = if layer.filter.is_some() {
            "a filter layer"
        } else if layer.plugin.is_some() {
            "a plugin's layer"
        } else {
            continue;
        };
        in_the_way.push((what, layer.name.as_str()));
    }
    let (what, name) = *in_the_way.first()?;
    let mut reason = format!("This artwork has {what} (\"{name}\"), which a HanaCreate artwork doesn't keep yet.");
    match in_the_way.len() - 1 {
        0 => {}
        1 => reason.push_str(" One more layer is in the way."),
        more => reason.push_str(&format!(" {more} more layers are in the way.")),
    }
    Some(MobileError::File { reason })
}

/// The layers `parent` holds, bottom first, their pixels read as the canvas has them.
fn saved_layers(
    doc: &Document,
    canvas: &Canvas,
    gpu: &Gpu,
    parent: Option<LayerId>,
) -> Result<Vec<SavedLayer>, MobileError> {
    let mut saved = Vec::new();
    for layer in doc.layers().iter().filter(|layer| layer.parent == parent) {
        let (name, visible, opacity, blend) =
            (layer.name.clone(), layer.visible, layer.opacity, native_blend(layer.blend));
        if layer.kind == LayerKind::Group {
            let children = saved_layers(doc, canvas, gpu, Some(layer.id))?;
            saved.push(SavedLayer::Group(bridge::Group { name, visible, opacity, blend, children }));
            continue;
        }
        let premultiplied = canvas.read_layer(gpu, layer.id).map_err(|e| file_error("reading a layer", e))?;
        let mask = match doc.mask_of(layer.id) {
            Some(mask_id) => {
                let premultiplied =
                    canvas.read_layer(gpu, mask_id).map_err(|e| file_error("reading a layer mask", e))?;
                let visible = doc.layer(mask_id).is_some_and(|mask| mask.visible);
                Some(bridge::Mask { visible, pixels: straight(premultiplied) })
            }
            None => None,
        };
        saved.push(SavedLayer::Paint(Paint {
            name,
            visible,
            opacity,
            blend,
            clipped: layer.clipped,
            mask,
            pixels: straight(premultiplied),
        }));
    }
    Ok(saved)
}

/// The layers the app holds, flat and bottom first, with `parent` holding them.
fn open_layers(
    saved: &[SavedLayer],
    parent: Option<LayerId>,
    next: &mut u64,
    pixels: &mut Vec<(LayerId, Vec<u8>)>,
) -> Vec<Layer> {
    let mut layers = Vec::new();
    for layer in saved {
        let id = LayerId(*next);
        *next = next.saturating_add(1);
        let (name, visible, opacity, blend, kind, clipped) = match layer {
            SavedLayer::Paint(paint) => (
                paint.name.clone(),
                paint.visible,
                paint.opacity,
                pipeline_blend(paint.blend),
                LayerKind::Paint,
                paint.clipped,
            ),
            SavedLayer::Group(group) => {
                (group.name.clone(), group.visible, group.opacity, pipeline_blend(group.blend), LayerKind::Group, false)
            }
        };
        layers.push(Layer {
            id,
            name,
            visible,
            opacity,
            blend,
            alpha_lock: false,
            clipped,
            locked: false,
            reference: false,
            kind,
            parent,
            collapsed: false,
            text: None,
            private: false,
            assisted: false,
            plugin: None,
            filter: None,
            marks: BTreeMap::new(),
        });
        match layer {
            SavedLayer::Group(group) => layers.extend(open_layers(&group.children, Some(id), next, pixels)),
            SavedLayer::Paint(paint) => {
                pixels.push((id, premultiplied(&paint.pixels)));
                if let Some(mask) = &paint.mask {
                    let mask_id = LayerId(*next);
                    *next = next.saturating_add(1);
                    layers.push(Layer {
                        id: mask_id,
                        name: "Layer Mask".to_owned(),
                        visible: mask.visible,
                        opacity: 1.0,
                        blend: BlendMode::Normal,
                        alpha_lock: false,
                        clipped: false,
                        locked: false,
                        reference: false,
                        kind: LayerKind::Mask,
                        parent: Some(id),
                        collapsed: false,
                        text: None,
                        private: false,
                        assisted: false,
                        plugin: None,
                        filter: None,
                        marks: BTreeMap::new(),
                    });
                    pixels.push((mask_id, premultiplied(&mask.pixels)));
                }
            }
        }
    }
    layers
}

fn native_blend(blend: BlendMode) -> NativeBlendMode {
    bridge::blend_from_name(blend.name()).unwrap_or(NativeBlendMode::Normal)
}

fn pipeline_blend(blend: NativeBlendMode) -> BlendMode {
    let name = bridge::blend_name(blend);
    (0..=BLEND_IDS).filter_map(BlendMode::from_id).find(|mode| mode.name() == name).unwrap_or(BlendMode::Normal)
}

fn legacy_dpi(doc: &Document) -> u32 {
    (doc.dpi.max(1.0).round() as u32).max(1)
}

fn native_dpi(document: &hanacreate_document::Document) -> f32 {
    let dpi = document.extent.dpi();
    let value = dpi.numerator() as f32 / dpi.denominator() as f32;
    if value.is_finite() && value > 0.0 { value } else { 300.0 }
}

/// A layer's pixels with straight alpha, as a package keeps them.
fn straight(premultiplied: Vec<u8>) -> Vec<u8> {
    let (pixels, _) = premultiplied.as_chunks::<4>();
    let mut straight = Vec::with_capacity(premultiplied.len());
    for &[r, g, b, a] in pixels {
        let alpha = u16::from(a);
        let over = |channel: u8| {
            if alpha == 0 { 0 } else { u8::try_from((u16::from(channel) * 255 + alpha / 2) / alpha).unwrap_or(u8::MAX) }
        };
        straight.extend_from_slice(&[over(r), over(g), over(b), a]);
    }
    straight
}

/// A layer's pixels premultiplied, as the canvas has them.
fn premultiplied(straight: &[u8]) -> Vec<u8> {
    let (pixels, _) = straight.as_chunks::<4>();
    let mut premultiplied = Vec::with_capacity(straight.len());
    for &[r, g, b, a] in pixels {
        let alpha = u16::from(a);
        let over = |channel: u8| u8::try_from((u16::from(channel) * alpha + 127) / 255).unwrap_or(u8::MAX);
        premultiplied.extend_from_slice(&[over(r), over(g), over(b), a]);
    }
    premultiplied
}

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// What the app says when a native save or open failed for `e`.
fn file_error(context: &str, e: impl std::fmt::Display) -> MobileError {
    crate::project::file_error(context, e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PointerKind, tests::sample};
    use hanacreate_document::LayerContent;
    use hanacreate_storage::{Package, StorageError};
    use std::path::Path;

    fn paint(name: &str, blend: NativeBlendMode, opacity: f32) -> SavedLayer {
        SavedLayer::Paint(Paint {
            name: name.to_owned(),
            visible: true,
            opacity,
            blend,
            clipped: false,
            mask: None,
            pixels: vec![51, 102, 153, 204],
        })
    }

    #[test]
    fn a_group_opens_its_children_above_it_in_the_group() {
        let saved = vec![
            paint("Paint", NativeBlendMode::Normal, 1.0),
            SavedLayer::Group(bridge::Group {
                name: "Ink".to_owned(),
                visible: false,
                opacity: 0.5,
                blend: NativeBlendMode::Multiply,
                children: vec![paint("Line", NativeBlendMode::Screen, 0.25)],
            }),
        ];
        let (mut next, mut pixels) = (1u64, Vec::new());
        let layers = open_layers(&saved, None, &mut next, &mut pixels);

        assert_eq!(layers.len(), 3, "the group and its one child join the layer");
        assert_eq!(layers[0].kind, LayerKind::Paint);
        assert_eq!(layers[0].parent, None);
        assert_eq!(layers[1].kind, LayerKind::Group);
        assert_eq!(layers[1].blend, BlendMode::Multiply);
        assert_eq!(layers[1].opacity, 0.5);
        assert!(!layers[1].visible);
        assert_eq!(layers[2].parent, Some(layers[1].id), "the child sits in the group, after it");
        assert_eq!(pixels.len(), 2, "a group has no pixels of its own");
    }

    #[test]
    fn every_blend_mode_survives_being_saved_and_opened() {
        for id in 0..=BLEND_IDS {
            let Some(mode) = BlendMode::from_id(id) else { continue };
            assert_eq!(pipeline_blend(native_blend(mode)), mode, "{}", mode.name());
        }
    }

    /// A stroke across the canvas at `y`, landed in its layer.
    fn draw(s: &CanvasSession, y: f32) {
        s.set_brush_size(0.3);
        s.stroke_begin(PointerKind::Finger, vec![sample(8.0, y, 0.0)]);
        s.stroke_add((1..8).map(|i| sample(8.0 + i as f32 * 8.0, y, i as f64 * 8.0)).collect());
        s.stroke_end(Vec::new());
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        if let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) {
            canvas.render_finished(gpu, &mut st.doc);
        }
    }

    fn save(s: &CanvasSession, path: &Path, keep_recent: u32) -> u32 {
        s.export_hanacreate(path.to_string_lossy().into_owned(), keep_recent).expect("saved")
    }

    fn tiles(document: &hanacreate_document::Document) -> Vec<hanacreate_document::ContentId> {
        document
            .layers
            .iter()
            .flat_map(|layer| match &layer.content {
                LayerContent::Raster(content) => content.tiles.values().copied().collect(),
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn an_artwork_saves_reopens_and_drops_its_oldest_generation() {
        let Some(s) = crate::tests::session(64, 64) else { return };
        let mut directory = std::env::temp_dir();
        directory.push(format!("hanacreate-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch directory");
        let path = directory.join("artwork.hanacreate");

        draw(&s, 16.0);
        assert_eq!(save(&s, &path, 1), 1, "a first save holds one generation");
        let oldest = {
            let package = Package::open(&path).unwrap();
            tiles(&package.current().unwrap().document)
        };
        assert!(!oldest.is_empty(), "the first generation holds the stroke's tile");

        draw(&s, 40.0);
        assert_eq!(save(&s, &path, 1), 1, "a bounded history keeps only the newest generation");

        let mut package = Package::open(&path).unwrap();
        assert_eq!(package.snapshots().len(), 1);
        let document = package.current().unwrap().document.clone();
        assert_eq!(document.revision, s.edits(), "the newest generation is the artwork as it is");
        assert_eq!(package.current().unwrap().parent, None, "the survivor has no parent");

        let opened = CanvasSession::open_hanacreate(path.to_string_lossy().into_owned()).expect("opened");
        assert_eq!(opened.name(), s.name());
        assert_eq!(
            opened.shared.lock().doc.layers().len(),
            s.shared.lock().doc.layers().len(),
            "the artwork reopens with its layers"
        );
        assert_eq!(opened.edits(), document.revision, "the reopened artwork carries on from the saved revision");

        let unpacked = bridge::unpack(&document, &mut package).expect("the current content reads");
        assert!(!unpacked.is_empty(), "the current content is in the package");
        for tile in oldest {
            assert!(
                matches!(package.object(tile), Err(StorageError::MissingObject(_))),
                "the dropped generation's tile left the package"
            );
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_clipped_layer_with_a_mask_saves_and_reopens_with_both() {
        let Some(s) = crate::tests::session(64, 64) else { return };
        let mut directory = std::env::temp_dir();
        directory.push(format!("hanacreate-native-mask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch directory");
        let path = directory.join("artwork.hanacreate");

        let base = s.layers()[0].id;
        let upper = s.add_layer();
        assert!(s.select_layer(base));
        draw(&s, 20.0);
        assert!(s.select_layer(upper));
        draw(&s, 44.0);
        assert!(s.set_layer_clipped(upper, true));
        assert!(s.add_mask(upper).is_some());

        save(&s, &path, 1);

        let package = Package::open(&path).unwrap();
        let document = package.current().unwrap().document.clone();
        let saved = document.layers.iter().find(|layer| layer.clipped).expect("the clipped layer is saved");
        assert!(saved.mask.is_some(), "the clipped layer keeps its mask");

        let opened = CanvasSession::open_hanacreate(path.to_string_lossy().into_owned()).expect("opened");
        let guard = opened.shared.lock();
        let doc = &guard.doc;
        let clipped = doc.layers().iter().find(|layer| layer.clipped).expect("the clipped layer reopens");
        assert_eq!(clipped.kind, LayerKind::Paint);
        let mask = doc.mask_of(clipped.id).expect("the layer keeps its mask");
        let mask_layer = doc.layer(mask).expect("the mask layer");
        assert_eq!(mask_layer.kind, LayerKind::Mask);
        assert_eq!(mask_layer.parent, Some(clipped.id));
        assert_eq!(
            doc.index_of(mask),
            doc.index_of(clipped.id).map(|index| index + 1),
            "the mask sits above its layer"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_refusal_names_the_layers_in_the_way() {
        let mut doc = Document::new(8, 8);
        let plugins = [
            doc.add_plugin_layer("org.example.plugin".to_owned(), "Plugin One"),
            doc.add_plugin_layer("org.example.plugin".to_owned(), "Plugin Two"),
        ];
        let names = plugins.map(|id| doc.layer(id).expect("a layer").name.clone());

        let MobileError::File { reason } = unsupported(&doc).expect("refused") else {
            panic!("a file error");
        };
        assert!(reason.contains(&format!("a plugin's layer (\"{}\")", names[0])), "{reason}");
        assert!(reason.contains("One more layer is in the way."), "{reason}");
    }

    #[test]
    fn pixels_come_back_as_they_went_in() {
        let pixels = vec![0, 0, 0, 0, 51, 102, 153, 204, 255, 255, 255, 255];
        let back = premultiplied(&straight(pixels.clone()));
        assert_eq!(back, pixels);
    }
}
