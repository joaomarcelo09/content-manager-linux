use super::Tree;
use cm_adapters::ac::preview::{Item, Outcome, Previews};
use cm_domain::content::{CarId, LayoutId, LayoutKind, SkinId, TrackId};
use std::fs;
use std::io::Cursor;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::sync::Arc;
use std::time::Duration;

fn png(width: u32, height: u32, value: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![value; (width * height * 3) as usize])
            .unwrap();
        writer.finish().unwrap();
    }
    bytes
}

fn jpeg() -> Vec<u8> {
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 90)
        .encode(&[123; 16 * 16 * 3], 16, 16, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    bytes
}

fn service(tree: &Tree) -> Previews {
    Previews::new(&tree.0, Arc::new(tree.index())).unwrap()
}

fn get(service: &Previews, item: Item) -> Outcome {
    service
        .request(&item)
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
}

fn car(name: &str) -> Item {
    Item::Car(CarId(name.into()))
}

fn thumbnail(service: &Previews, item: Item, width: u32, height: u32) -> Arc<[u8]> {
    let Outcome::Thumbnail(bytes) = get(service, item) else {
        panic!("expected thumbnail");
    };
    let mut reader = png::Decoder::new(Cursor::new(bytes.as_ref()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (width, height));
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    bytes
}

#[test]
fn scales_reuses_and_invalidates_per_installation() {
    let a = Tree::new();
    let b = Tree::new();
    let path = "cars/one/ui/badge.png";
    let red = png(1024, 256, 100);
    a.write(path, &red);
    b.write(path, &red);
    let first = service(&a);
    let second = service(&b);
    let original = thumbnail(&first, car("one"), 512, 128);
    let hit = thumbnail(&first, car("one"), 512, 128);
    assert!(Arc::ptr_eq(&original, &hit));
    let other = thumbnail(&second, car("one"), 512, 128);
    assert!(!Arc::ptr_eq(&original, &other));
    a.write(path, png(1024, 256, 101));
    assert_ne!(original, thumbnail(&first, car("one"), 512, 128));
    fs::remove_file(a.0.join(path)).unwrap();
    assert_eq!(get(&first, car("one")), Outcome::Missing);
    assert_eq!(original, thumbnail(&second, car("one"), 512, 128));
}

#[test]
fn priority_changes_and_eviction_do_not_leave_stale_results() {
    let tree = Tree::new();
    let path = "cars/a/ui/preview.png";
    tree.write("cars/a/ui/preview.jpg", jpeg());
    tree.write(path, png(3, 2, 0));
    let previews = service(&tree);
    let first = thumbnail(&previews, car("a"), 3, 2);
    for value in 1..=16 {
        tree.write(path, png(3, 2, value));
        thumbnail(&previews, car("a"), 3, 2);
    }
    tree.write(path, png(3, 2, 0));
    let rebuilt = thumbnail(&previews, car("a"), 3, 2);
    assert_eq!(first, rebuilt);
    assert!(!Arc::ptr_eq(&first, &rebuilt));
    tree.write("cars/a/ui/badge.png", png(4, 5, 1));
    thumbnail(&previews, car("a"), 4, 5);
    fs::remove_file(tree.0.join("cars/a/ui/badge.png")).unwrap();
    fs::remove_file(tree.0.join(path)).unwrap();
    thumbnail(&previews, car("a"), 16, 16);
}

#[test]
fn fixed_candidates_require_scoped_index_membership() {
    let tree = Tree::new();
    tree.dir("cars/b");
    tree.write("cars/a/skins/red/preview.jpg", jpeg());
    tree.write("tracks/a/ui/ui_track.json", br#"{"name":"A"}"#);
    tree.write("tracks/a/ui/preview.jpeg", jpeg());
    tree.write("tracks/a/ui/short/preview.png", png(1, 1024, 3));
    tree.dir("tracks/b/ui");
    let previews = service(&tree);
    let skin = |parent: &str| {
        Item::Skin(SkinId {
            car: CarId(parent.into()),
            folder: "red".into(),
        })
    };
    let layout = |parent: &str, kind| {
        Item::Layout(LayoutId {
            track: TrackId(parent.into()),
            kind,
        })
    };
    let short = LayoutKind::Named("short".into());
    thumbnail(&previews, skin("a"), 16, 16);
    thumbnail(&previews, Item::Track(TrackId("a".into())), 16, 16);
    thumbnail(&previews, layout("a", LayoutKind::Default), 16, 16);
    thumbnail(&previews, layout("a", short.clone()), 1, 512);
    tree.write("cars/b/skins/red/preview.jpg", jpeg());
    tree.write("tracks/b/ui/short/preview.png", png(2, 2, 0));
    assert_eq!(get(&previews, skin("b")), Outcome::Invalid);
    assert_eq!(get(&previews, layout("b", short)), Outcome::Invalid);
    assert_eq!(get(&previews, car("b")), Outcome::Missing);
    for name in ["../a", "/tmp", "https://example.invalid", "unknown"] {
        assert_eq!(get(&previews, car(name)), Outcome::Invalid);
    }
}

#[test]
fn unsafe_components_are_rejected_even_in_an_index() {
    let tree = Tree::new();
    tree.write("cars/a/ui/badge.png", png(1, 1, 1));
    let mut index = tree.index();
    index.cars[0].id = CarId("../cars/a".into());
    let index = Arc::new(index);
    let alias = tree.0.join("alias");
    symlink(&tree.0, &alias).unwrap();
    assert!(Previews::new(&alias, index.clone()).is_err());
    let previews = Previews::new(&tree.0, index).unwrap();
    assert_eq!(get(&previews, car("../cars/a")), Outcome::Invalid);
}

#[test]
fn unsafe_sources_and_replaced_roots_cannot_reuse_cached_previews() {
    let tree = Tree::new();
    let outside = Tree::new();
    let bytes = png(3, 4, 5);
    outside.write("badge.png", &bytes);
    tree.write("cars/a/ui/badge.png", &bytes);
    let previews = service(&tree);
    thumbnail(&previews, car("a"), 3, 4);
    let ui = tree.0.join("cars/a/ui");
    let file = ui.join("badge.png");
    fs::remove_file(&file).unwrap();
    symlink(outside.0.join("badge.png"), &file).unwrap();
    assert_eq!(get(&previews, car("a")), Outcome::Invalid);
    fs::remove_file(&file).unwrap();
    fs::hard_link(outside.0.join("badge.png"), &file).unwrap();
    assert_eq!(get(&previews, car("a")), Outcome::Invalid);
    fs::remove_file(&file).unwrap();
    let _socket = UnixListener::bind(&file).unwrap();
    assert_eq!(get(&previews, car("a")), Outcome::Invalid);
    fs::remove_file(&file).unwrap();
    fs::remove_dir(&ui).unwrap();
    symlink(&outside.0, &ui).unwrap();
    assert_eq!(get(&previews, car("a")), Outcome::Invalid);
    fs::rename(tree.0.join("cars"), tree.0.join("old")).unwrap();
    tree.write("cars/a/ui/badge.png", bytes);
    assert_eq!(get(&previews, car("a")), Outcome::Invalid);
}

#[test]
fn malformed_and_excessive_sources_do_not_hide_other_items() {
    let tree = Tree::new();
    let path = "cars/bad/ui/preview.png";
    tree.write(path, []);
    tree.write("cars/bad/ui/preview.jpg", jpeg());
    tree.write("cars/good/ui/preview.png", png(2, 3, 7));
    let previews = service(&tree);
    let mut png_bytes = png(4, 4, 7);
    png_bytes.pop();
    let mut oversized = png(1, 1, 0);
    oversized[16..20].copy_from_slice(&8193_u32.to_be_bytes());
    for bytes in [vec![], png_bytes, oversized, jpeg()] {
        tree.write(path, bytes);
        assert_eq!(get(&previews, car("bad")), Outcome::Invalid);
    }
    fs::File::create(tree.0.join(path))
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert_eq!(get(&previews, car("bad")), Outcome::Invalid);
    fs::remove_file(tree.0.join(path)).unwrap();
    thumbnail(&previews, car("bad"), 16, 16);
    let mut truncated = jpeg();
    truncated.pop();
    tree.write("cars/bad/ui/preview.jpg", truncated);
    let bad = previews.request(&car("bad"));
    thumbnail(&previews, car("good"), 2, 3);
    assert_eq!(
        bad.recv_timeout(Duration::from_secs(5)).unwrap(),
        Outcome::Invalid
    );
}
