use hanacreate_document::{
    BlendMode, CanvasExtent, CanvasUnit, ColorProfile, ContentId, Document, DocumentId, Layer, LayerContent, LayerId,
    Opacity, PixelFormat, RasterContent, Rational, TileCoord,
};
use hanacreate_storage::{
    HistoryPolicy, ObjectSource, Package, SaveOptions, SqliteDocumentStore, StorageError, StreamObjectSource,
    content_id, save_atomic,
};
use std::collections::BTreeMap;
use std::io::Write;
use std::time::Instant;

struct Objects(BTreeMap<[u8; 32], Vec<u8>>);
impl ObjectSource for Objects {
    fn object(&self, id: ContentId) -> Result<Vec<u8>, StorageError> {
        self.0.get(id.digest()).cloned().ok_or(StorageError::MissingObject(id))
    }
}
impl StreamObjectSource for Objects {
    fn object_len(&self, id: ContentId) -> Result<u64, StorageError> {
        self.0.get(id.digest()).map(|bytes| bytes.len() as u64).ok_or(StorageError::MissingObject(id))
    }
    fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
        let bytes = self.0.get(id.digest()).ok_or(StorageError::MissingObject(id))?;
        output.write_all(bytes).map_err(StorageError::Io)
    }
}

fn make_case(width: u32, height: u32) -> Result<(Document, Objects), Box<dyn std::error::Error>> {
    let mut tiles = BTreeMap::new();
    let mut objects = BTreeMap::new();
    let columns = width.div_ceil(256);
    let rows = height.div_ceil(256);
    for y in 0..rows {
        for x in 0..columns {
            if (x + y * 3) % 4 != 0 {
                continue;
            }
            let mut seed = u64::from(x) << 32 | u64::from(y);
            let mut bytes = vec![0u8; 256 * 256 * 4];
            for byte in &mut bytes {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                *byte = seed as u8;
            }
            let id = content_id(&bytes);
            tiles.insert(TileCoord { x: x as i32, y: y as i32 }, id);
            objects.insert(*id.digest(), bytes);
        }
    }
    let extent = CanvasExtent::new(
        Rational::new(u64::from(width), 1)?,
        Rational::new(u64::from(height), 1)?,
        CanvasUnit::Pixel,
        Rational::new(300, 1)?,
    )?;
    let layer = Layer {
        id: LayerId::from_bytes([1; 16]),
        name: "Sparse raster".into(),
        visible: true,
        opacity: Opacity::OPAQUE,
        blend_mode: BlendMode::Normal,
        clipped: false,
        mask: None,
        content: LayerContent::Raster(RasterContent { tile_size: 256, pixel_format: PixelFormat::Rgba8Linear, tiles }),
    };
    Ok((
        Document {
            id: DocumentId::from_bytes([2; 16]),
            title: format!("{width}x{height}"),
            extent,
            color_profile: ColorProfile::Srgb,
            revision: 1,
            layers: vec![layer],
        },
        Objects(objects),
    ))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("hanacreate-storage-bakeoff-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        let (document, mut objects) = make_case(width, height)?;
        let package_path = root.join(format!("{width}x{height}.hanacreate"));
        let sqlite_path = root.join(format!("{width}x{height}.sqlite"));
        let options = SaveOptions { history: HistoryPolicy { keep_recent: Some(2) }, ..SaveOptions::default() };

        let start = Instant::now();
        let _first_package_report = save_atomic(&package_path, &document, &objects, &options)?;
        let package_first_save = start.elapsed();
        let mut second_document = document.clone();
        second_document.revision = 2;
        second_document.title.push_str(" revision 2");
        let second_options = SaveOptions { reuse_existing: true, ..options.clone() };
        let start = Instant::now();
        let package_report = save_atomic(&package_path, &second_document, &objects, &second_options)?;
        let package_second_save = start.elapsed();
        let start = Instant::now();
        let mut package = Package::open(&package_path)?;
        let package_open = start.elapsed();
        let package_read_start = Instant::now();
        if let Some(id) = document.layers.first().and_then(|layer| match &layer.content {
            LayerContent::Raster(raster) => raster.tiles.values().next().copied(),
            _ => None,
        }) {
            let _ = package.object(id)?;
        }
        let package_read = package_read_start.elapsed();

        let start = Instant::now();
        let mut sqlite = SqliteDocumentStore::open(&sqlite_path)?;
        let sqlite_initial_open = start.elapsed();
        let start = Instant::now();
        let _first_sqlite_report = sqlite.save(&document, &objects, 1, None)?;
        let sqlite_first_save = start.elapsed();
        let start = Instant::now();
        let sqlite_report = sqlite.save(&second_document, &objects, 2, None)?;
        sqlite.checkpoint_wal()?;
        let sqlite_second_save = start.elapsed();
        drop(sqlite);
        let start = Instant::now();
        let mut sqlite = SqliteDocumentStore::open(&sqlite_path)?;
        let sqlite_open = start.elapsed();
        let sqlite_read_start = Instant::now();
        if let Some(id) = document.layers.first().and_then(|layer| match &layer.content {
            LayerContent::Raster(raster) => raster.tiles.values().next().copied(),
            _ => None,
        }) {
            let mut sink = Vec::new();
            sqlite.read_object_to(id, &mut sink)?;
        }

        let sqlite_read = sqlite_read_start.elapsed();

        // Add one new sparse tile after the unchanged-object revision. This models an edit that
        // appends one object while the rest of the document is unchanged.
        let mut seed = u64::from(width) << 32 | u64::from(height) | 0xA5A5_5A5A;
        let mut new_tile = vec![0u8; 256 * 256 * 4];
        for byte in &mut new_tile {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *byte = seed as u8;
        }
        let new_tile_id = content_id(&new_tile);
        objects.0.insert(*new_tile_id.digest(), new_tile);
        let mut third_document = second_document.clone();
        third_document.revision = 3;
        third_document.title.push_str(" with one edited tile");
        let Some(layer) = third_document.layers.first_mut() else {
            return Err("benchmark raster layer is missing".into());
        };
        let LayerContent::Raster(raster) = &mut layer.content else {
            return Err("benchmark layer is not raster content".into());
        };
        raster.tiles.insert(TileCoord { x: 0, y: 0 }, new_tile_id);

        drop(package);
        let start = Instant::now();
        let package_append_report = save_atomic(&package_path, &third_document, &objects, &second_options)?;
        let package_append = start.elapsed();
        let start = Instant::now();
        let sqlite_append_report = sqlite.save(&third_document, &objects, 3, Some("one edited tile"))?;
        sqlite.checkpoint_wal()?;
        let sqlite_append = start.elapsed();

        println!("{width}x{height}: objects={} plain_bytes={}", objects.0.len(), package_report.plain_bytes);
        println!(
            "  HNCREAT1 first_save={package_first_save:?} second_save={package_second_save:?} open={package_open:?} object_read={package_read:?} bytes={}",
            package_report.package_bytes
        );
        println!(
            "  SQLite   open_initial={sqlite_initial_open:?} first_save={sqlite_first_save:?} second_save={sqlite_second_save:?} reopen={sqlite_open:?} object_read={sqlite_read:?} bytes={}",
            std::fs::metadata(&sqlite_path)?.len()
        );
        println!(
            "  object reuse: HNCREAT1 reused={} written={}; SQLite reused={} inserted={}",
            package_report.objects_reused,
            package_report.objects_written,
            sqlite_report.objects_reused,
            sqlite_report.objects_inserted
        );
        println!(
            "  one-tile edit: HNCREAT1 save={package_append:?} bytes={} reused={} written={}; SQLite save={sqlite_append:?} bytes={} reused={} inserted={}",
            package_append_report.package_bytes,
            package_append_report.objects_reused,
            package_append_report.objects_written,
            std::fs::metadata(&sqlite_path)?.len(),
            sqlite_append_report.objects_reused,
            sqlite_append_report.objects_inserted
        );
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}
