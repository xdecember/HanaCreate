use hanacreate_document::{
    AffineTransform, BrushId, BrushInput, BrushNode, BrushNodeId, BrushNodeKind, BrushProgram, CanvasExtent,
    CanvasUnit, ColorProfile, Document, DocumentId, Fixed, Layer, LayerContent, LayerId, LinearRgba16,
    ProceduralStroke, Rational, StampShape, StandardPaintOperationKind, StrokeSample,
};
use hanacreate_engine::{DocumentObjectStore, DocumentSession, StrokeId, StrokeTemplate, stroke_input_channel};
use hanacreate_renderer::{LogicalTileSpec, render_procedural_stroke, render_standard_paint_layer_tile};
use hanacreate_storage::{
    HistoryPolicy, ObjectSource, Package, SaveOptions, SqliteDocumentStore, StorageError, StreamObjectSource,
    save_atomic,
};
use std::collections::BTreeMap;
use std::io::Write;

struct SessionObjects(std::sync::Arc<DocumentObjectStore>);
impl ObjectSource for SessionObjects {
    fn object(&self, id: hanacreate_document::ContentId) -> Result<Vec<u8>, StorageError> {
        self.0
            .get_object(id)
            .map_err(|error| StorageError::Manifest(error.to_string()))?
            .map(|bytes| bytes.to_vec())
            .ok_or(StorageError::MissingObject(id))
    }
}
impl StreamObjectSource for SessionObjects {
    fn object_len(&self, id: hanacreate_document::ContentId) -> Result<u64, StorageError> {
        self.0
            .get_object(id)
            .map_err(|error| StorageError::Manifest(error.to_string()))?
            .map(|bytes| bytes.len() as u64)
            .ok_or(StorageError::MissingObject(id))
    }
    fn write_object(&self, id: hanacreate_document::ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
        let bytes = self
            .0
            .get_object(id)
            .map_err(|error| StorageError::Manifest(error.to_string()))?
            .ok_or(StorageError::MissingObject(id))?;
        output.write_all(&bytes).map_err(StorageError::Io)
    }
}

fn session_objects(objects: &DocumentObjectStore) -> SessionObjects {
    SessionObjects(std::sync::Arc::new(objects.clone()))
}

fn document() -> Result<Document, Box<dyn std::error::Error>> {
    let rational = |value| Rational::new(value, 1);
    Ok(Document {
        id: DocumentId::from_bytes([1; 16]),
        title: "Native Standard Paint acceptance".into(),
        extent: CanvasExtent::new(rational(1920)?, rational(1080)?, CanvasUnit::Pixel, rational(300)?)?,
        color_profile: ColorProfile::Srgb,
        revision: 0,
        layers: vec![Layer::standard(LayerId::from_bytes([2; 16]), "Standard")],
    })
}

fn template() -> StrokeTemplate {
    StrokeTemplate {
        brush_id: BrushId::from_bytes([3; 16]),
        brush_version: 1,
        program: BrushProgram {
            nodes: vec![
                BrushNode { id: BrushNodeId(0), kind: BrushNodeKind::Input(BrushInput::Constant(Fixed::ONE)) },
                BrushNode { id: BrushNodeId(1), kind: BrushNodeKind::Input(BrushInput::Pressure) },
            ],
            diameter_output: BrushNodeId(0),
            opacity_output: BrushNodeId(1),
            shape: StampShape::Circle,
            spacing: Fixed::from_raw(250_000),
        },
        base_diameter: Fixed::from_raw(8 * Fixed::SCALE),
        color: LinearRgba16 { red: 65_535, green: 5_000, blue: 1_000, alpha: 65_535 },
        blend_mode: hanacreate_document::BlendMode::Multiply,
        deterministic_seed: 17,
        transform: AffineTransform::default(),
    }
}

fn sample(x: i64, timestamp_ns: u64, pressure: u16) -> StrokeSample {
    StrokeSample {
        x: Fixed::from_raw(x),
        y: Fixed::from_raw(500 * Fixed::SCALE),
        pressure,
        tilt_x: 100,
        tilt_y: -50,
        azimuth: 0,
        timestamp_ns,
    }
}

fn stroke_from_document(
    document: &Document,
    objects: &DocumentObjectStore,
) -> Result<ProceduralStroke, Box<dyn std::error::Error>> {
    let layer = document.layers.first().ok_or_else(|| std::io::Error::other("Standard layer missing"))?;
    let LayerContent::StandardPaint(content) = &layer.content else {
        return Err(std::io::Error::other("expected Standard Paint").into());
    };
    let operation = content.operations.first().ok_or_else(|| std::io::Error::other("paint operation missing"))?;
    let StandardPaintOperationKind::ProceduralStroke { payload } = &operation.kind else {
        return Err(std::io::Error::other("expected procedural payload reference").into());
    };
    let bytes = objects.get_object(*payload)?.ok_or_else(|| std::io::Error::other("stroke object missing"))?;
    Ok(ProceduralStroke::decode_payload(&bytes)?)
}

#[test]
fn create_paint_render_save_close_reopen_and_render_at_a_different_density() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = DocumentSession::new(document()?)?;
    let (sender, mut receiver) = stroke_input_channel();
    let id = StrokeId::from_bytes([4; 16]);
    sender.begin_stroke(id, LayerId::from_bytes([2; 16]), template(), sample(500 * Fixed::SCALE, 1, 65_535))?;
    sender.append_samples(id, vec![sample(600 * Fixed::SCALE, 2, 52_000)])?;
    sender.end_stroke(id)?;
    assert_eq!(session.process_input(&mut receiver)?, 3);
    let painted = session.document().clone();
    assert_eq!(painted.revision, 1);

    let stored_objects = session.objects();
    let object_source = session_objects(&stored_objects);
    let stroke = stroke_from_document(&painted, &stored_objects)?;
    assert_eq!(stroke.payload_version, hanacreate_document::CURRENT_PROCEDURAL_STROKE_VERSION);
    assert_eq!(stroke.blend_mode, hanacreate_document::BlendMode::Multiply);
    let preview_density = render_procedural_stroke(
        &stroke,
        LogicalTileSpec {
            origin_x: 480.0,
            origin_y: 480.0,
            width: 256,
            height: 128,
            pixels_per_logical_unit_x: 1.0,
            pixels_per_logical_unit_y: 1.0,
        },
    )?;
    assert!(preview_density.pixels.iter().any(|pixel| pixel.alpha > 0));
    let render_snapshot = session.render_snapshot();
    let standard_layer =
        render_snapshot.document.layers.first().ok_or_else(|| std::io::Error::other("Standard layer missing"))?;
    let composed_layer = render_standard_paint_layer_tile(
        standard_layer,
        &render_snapshot.objects,
        LogicalTileSpec {
            origin_x: 480.0,
            origin_y: 480.0,
            width: 256,
            height: 128,
            pixels_per_logical_unit_x: 1.0,
            pixels_per_logical_unit_y: 1.0,
        },
    )?;
    assert!(composed_layer.pixels.iter().any(|pixel| pixel.alpha > 0));

    let payload_id = match painted.layers.first().map(|layer| &layer.content) {
        Some(LayerContent::StandardPaint(content)) => match content.operations.first().map(|operation| &operation.kind)
        {
            Some(StandardPaintOperationKind::ProceduralStroke { payload }) => *payload,
            _ => return Err(std::io::Error::other("stroke payload reference missing").into()),
        },
        _ => return Err(std::io::Error::other("Standard Paint layer missing").into()),
    };

    let mut sqlite = SqliteDocumentStore::open_in_memory()?;
    let report = sqlite.save(&painted, &object_source, 100, Some("First stroke"))?;
    let reopened = sqlite.revision(report.revision_id)?.document;
    assert_eq!(reopened, painted);
    let mut reopened_payload = Vec::new();
    sqlite.read_object_to(payload_id, &mut reopened_payload)?;
    let reopened_session =
        DocumentSession::new_with_objects(reopened, BTreeMap::from([(*payload_id.digest(), reopened_payload)]))?;
    let high_density = render_procedural_stroke(
        &stroke_from_document(reopened_session.document(), &reopened_session.objects())?,
        LogicalTileSpec {
            origin_x: 480.0,
            origin_y: 480.0,
            width: 1024,
            height: 512,
            pixels_per_logical_unit_x: 4.0,
            pixels_per_logical_unit_y: 4.0,
        },
    )?;
    assert!(high_density.pixels.iter().any(|pixel| pixel.alpha > 0));

    let path = std::env::temp_dir().join(format!("hanacreate-native-acceptance-{}.hanacreate", std::process::id()));
    let options = SaveOptions { history: HistoryPolicy { keep_recent: Some(1) }, ..SaveOptions::default() };
    save_atomic(&path, &painted, &object_source, &options)?;
    let mut package = Package::open(&path)?;
    let package_document = package.current()?.document.clone();
    assert_eq!(package_document, painted);
    let package_payload = package.object(payload_id)?;
    let package_session =
        DocumentSession::new_with_objects(package_document, BTreeMap::from([(*payload_id.digest(), package_payload)]))?;
    assert_eq!(stroke_from_document(package_session.document(), &package_session.objects())?, stroke);
    std::fs::remove_file(path)?;
    Ok(())
}
