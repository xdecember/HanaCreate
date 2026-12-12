use std::fs;

use image::{Rgba, RgbaImage};
use procraft_core::{CanvasSession, PagesOutcome, import_pages};

#[test]
fn pdf_pages_above_the_old_layer_cap_are_saved_as_file_backed_layers() {
    let root = std::env::temp_dir().join(format!("procraft-pdf-streaming-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let pages = root.join("pages");
    let artwork = root.join("artwork");
    fs::create_dir_all(&pages).unwrap();
    fs::create_dir_all(&artwork).unwrap();

    let first = pages.join("page-1.png");
    RgbaImage::from_pixel(2, 2, Rgba([255, 255, 255, 255])).save(&first).unwrap();
    for page in 2..=1_001 {
        fs::copy(&first, pages.join(format!("page-{page}.png"))).unwrap();
    }

    assert_eq!(
        import_pages(
            pages.to_string_lossy().into_owned(),
            1_001,
            2,
            2,
            300.0,
            artwork.to_string_lossy().into_owned(),
            "Long PDF".to_owned(),
        ),
        PagesOutcome::Imported
    );
    assert_eq!(fs::read_dir(artwork.join("layers")).unwrap().count(), 1_001);

    let session = CanvasSession::open(artwork.to_string_lossy().into_owned()).unwrap();
    assert_eq!(session.layers().len(), 1_001);
    drop(session);
    fs::remove_dir_all(root).unwrap();
}
