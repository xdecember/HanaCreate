use hanacreate_bridge::{self as bridge, Canvas as NativeCanvas, Mask, Paint, SavedLayer};
use hanacreate_document::BlendMode as NativeBlendMode;
use hanacreate_storage::{HistoryPolicy, SaveOptions, save_atomic};
use procraft_engine::document::{Document, LayerId, LayerKind};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(serde::Deserialize)]
struct SavedDocument {
    name: String,
    document: Document,
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mode = arguments.first().map(String::as_str).ok_or("missing mode")?;
    let directory = Path::new(arguments.get(1).map(String::as_str).ok_or("missing directory")?);
    match mode {
        "prepare" => prepare(directory),
        "save" => {
            let output = Path::new(arguments.get(2).map(String::as_str).ok_or("missing output")?);
            save(directory, output)
        }
        _ => Err("unknown mode".into()),
    }
}

fn prepare(directory: &Path) -> Result<(), Box<dyn Error>> {
    let clip = std::env::var("HANACREATE_CLIP_TEST_FILE")?;
    fs::create_dir_all(directory)?;
    let outcome = procraft_core::import_clip(clip, directory.to_string_lossy().into_owned(), "Real canvas".to_owned());
    println!("import: {outcome:?}");
    Ok(())
}

fn save(directory: &Path, output: &Path) -> Result<(), Box<dyn Error>> {
    let artwork: SavedDocument = serde_json::from_str(&fs::read_to_string(directory.join("artwork.json"))?)?;
    let document = artwork.document;
    let layers = saved_layers(&document, directory, None)?;
    let canvas = NativeCanvas {
        width: document.width(),
        height: document.height(),
        dpi: (document.dpi.max(1.0).round() as u32).max(1),
    };
    let pixels: u64 = layers.iter().map(layer_bytes).sum();
    let started = Instant::now();
    let packed = bridge::pack(canvas, &artwork.name, 1, &layers)?;
    let pack_ms = started.elapsed().as_millis();
    let pack_hwm_kb = hwm_kb();
    let started = Instant::now();
    let report = save_atomic(
        output,
        &packed.document,
        &packed.objects,
        &SaveOptions {
            saved_at_unix_ms: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64),
            label: None,
            reuse_existing: false,
            history: HistoryPolicy { keep_recent: Some(1) },
        },
    )?;
    let save_ms = started.elapsed().as_millis();
    let save_hwm_kb = hwm_kb();
    println!("canvas: {}x{}", document.width(), document.height());
    println!("layers: {} pixel bytes: {}", layers.len(), pixels);
    println!(
        "objects: {} wrote: {} reused: {}",
        report.objects_written + report.objects_reused,
        report.objects_written,
        report.objects_reused
    );
    println!("plain bytes: {}", report.plain_bytes);
    println!("package bytes: {}", report.package_bytes);
    println!("pack ms: {pack_ms} save ms: {save_ms} total ms: {}", pack_ms + save_ms);
    println!("peak KB after pack: {pack_hwm_kb} after save: {save_hwm_kb}");
    Ok(())
}

fn layer_bytes(layer: &SavedLayer) -> u64 {
    match layer {
        SavedLayer::Paint(paint) => {
            paint.pixels.len() as u64 + paint.mask.as_ref().map_or(0, |mask| mask.pixels.len() as u64)
        }
        SavedLayer::Group(group) => group.children.iter().map(layer_bytes).sum(),
    }
}

fn saved_layers(
    document: &Document,
    directory: &Path,
    parent: Option<LayerId>,
) -> Result<Vec<SavedLayer>, Box<dyn Error>> {
    let mut saved = Vec::new();
    for layer in document.layers().iter().filter(|layer| layer.parent == parent && layer.kind != LayerKind::Mask) {
        let blend = match bridge::blend_from_name(layer.blend.name()) {
            Some(blend) => blend,
            None => NativeBlendMode::Normal,
        };
        if layer.kind == LayerKind::Group {
            let children = saved_layers(document, directory, Some(layer.id))?;
            saved.push(SavedLayer::Group(bridge::Group {
                name: layer.name.clone(),
                visible: layer.visible,
                opacity: layer.opacity,
                blend,
                children,
            }));
            continue;
        }
        let pixels = read_pixels(directory, layer.id, document.width(), document.height())?;
        let mask = document
            .mask_of(layer.id)
            .map(|id| -> Result<Mask, Box<dyn Error>> {
                let visible = document.layer(id).is_some_and(|mask| mask.visible);
                Ok(Mask { visible, pixels: read_pixels(directory, id, document.width(), document.height())? })
            })
            .transpose()?;
        saved.push(SavedLayer::Paint(Paint {
            name: layer.name.clone(),
            visible: layer.visible,
            opacity: layer.opacity,
            blend,
            clipped: layer.clipped,
            mask,
            pixels,
        }));
    }
    Ok(saved)
}

fn read_pixels(directory: &Path, id: LayerId, width: u32, height: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    let path: PathBuf = directory.join("layers").join(format!("{}.png", id.0));
    if !path.exists() {
        return Ok(vec![0; width as usize * height as usize * 4]);
    }
    let image = image::open(path)?;
    Ok(image.to_rgba8().into_raw())
}

fn hwm_kb() -> u64 {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status.lines().find_map(|line| {
                line.strip_prefix("VmHWM:")
                    .and_then(|value| value.split_whitespace().next())
                    .and_then(|value| value.parse().ok())
            })
        })
        .unwrap_or(0)
}
