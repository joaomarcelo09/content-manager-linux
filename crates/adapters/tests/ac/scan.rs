use super::{state, Tree};
use cm_adapters::ac::scan::{Event, Operation, Outcome, Scanner};
use cm_domain::content::{ContentIndex, Problem};
use cm_domain::Locations;
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn locations(tree: &Tree) -> Locations {
    Locations {
        cache: tree.0.join("cache/content-manager-linux"),
        config: tree.0.join("config"),
        data: tree.0.join("data"),
        state: tree.0.join("state"),
    }
}

fn cache_file(paths: &Locations) -> PathBuf {
    let mut entries = fs::read_dir(&paths.cache).unwrap();
    let path = entries.next().unwrap().unwrap().path();
    assert!(entries.next().is_none());
    path
}

fn mixed(tree: &Tree, pairs: usize) {
    for i in 0..pairs {
        let car = format!("cars/car-{i:04}");
        tree.write(
            &format!("{car}/ui/ui_car.json"),
            format!(r#"{{"name":"Car {i}"}}"#),
        );
        tree.write(
            &format!("{car}/skins/red/ui_skin.json"),
            br#"{"skinname":"Red"}"#,
        );
        let track = format!("tracks/track-{i:04}/ui");
        tree.write(&format!("{track}/ui_track.json"), br#"{"name":"Course"}"#);
        tree.write(
            &format!("{track}/short/ui_track.json"),
            br#"{"name":"Short"}"#,
        );
    }
    tree.write("cars/car-0000/skins/broken/ui_skin.json", b"{");
}

fn event(op: &Operation) -> Event {
    op.events.recv_timeout(Duration::from_secs(60)).unwrap()
}

fn cached(op: &Operation) -> Arc<ContentIndex> {
    let Event::Cached { id, index, elapsed } = event(op) else {
        panic!("expected cached data before revalidation");
    };
    assert_eq!(id, op.id);
    println!("cache_ready_us={}", elapsed.as_micros());
    index
}

fn finished(op: &Operation) -> Outcome {
    let Event::Finished { id, outcome, .. } = event(op) else {
        panic!("unexpected cache hit");
    };
    assert_eq!(id, op.id);
    outcome
}

fn completed(op: &Operation, saved: bool) -> Arc<ContentIndex> {
    let Outcome::Completed {
        index,
        persisted,
        scan_time,
    } = finished(op)
    else {
        panic!("expected completed scan");
    };
    assert_eq!(persisted, saved);
    println!("scan_us={}", scan_time.as_micros());
    index
}

#[test]
fn synthetic_scale_probe() {
    let tree = Tree::new();
    let sandbox = Tree::new();
    let paths = locations(&sandbox);
    mixed(&tree, 500);
    let before = state(&tree.0);
    let scanner = Scanner::new(tree.0.clone(), &paths).unwrap();
    let cold = scanner.startup();
    let mut previous = None;
    for progress in &cold.progress {
        assert_eq!(progress.id, cold.id);
        if let Some(last) = previous {
            assert!(progress.elapsed - last >= Duration::from_millis(100));
        }
        previous = Some(progress.elapsed);
    }
    assert!(previous.is_some());
    let index = completed(&cold, true);
    assert_eq!((index.cars.len(), index.tracks.len()), (500, 500));
    assert_eq!(
        index.cars[0].skins[0].warnings[0].problem,
        Problem::Malformed
    );
    assert_eq!(index.tracks[0].layouts.len(), 2);
    assert_eq!(*index, tree.index());
    drop(scanner);

    for _ in 0..5 {
        let scanner = Scanner::new(tree.0.clone(), &paths).unwrap();
        let warm = scanner.startup();
        assert_eq!(cached(&warm), index);
        assert_eq!(completed(&warm, true), index);
    }

    let scanner = Scanner::new(tree.0.clone(), &paths).unwrap();
    let interrupted = scanner.rescan();
    interrupted.progress.recv().unwrap();
    let requested = Instant::now();
    assert!(scanner.cancel(interrupted.id));
    let restart = scanner.rescan();
    assert!(matches!(finished(&interrupted), Outcome::Cancelled));
    let ack = requested.elapsed();
    println!("cancel_ack_us={}", ack.as_micros());
    assert!(ack < Duration::from_secs(1));
    assert_eq!(completed(&restart, true), index);
    fs::write(cache_file(&paths), b"corrupted").unwrap();
    assert_eq!(completed(&scanner.startup(), true), index);
    let restored = scanner.startup();
    assert_eq!(cached(&restored), index);
    assert_eq!(completed(&restored, true), index);
    assert_eq!(state(&tree.0), before);
}

#[test]
fn revalidation_refresh_and_failure_preserve_last_success() {
    let tree = Tree::new();
    let sandbox = Tree::new();
    let paths = locations(&sandbox);
    tree.dir("cars/original");
    let scanner = Scanner::new(tree.0.clone(), &paths).unwrap();
    let first = completed(&scanner.startup(), true);
    tree.write("cars/original/ui/ui_car.json", br#"{"name":"New"}"#);
    let warm = scanner.startup();
    assert_eq!(cached(&warm), first);
    assert_eq!(completed(&warm, true).cars[0].name, "New");
    fs::remove_dir_all(tree.0.join("cars/original")).unwrap();
    tree.dir("tracks/added");
    let refreshed = completed(&scanner.rescan(), true);
    assert!(refreshed.cars.is_empty());
    assert_eq!(refreshed.tracks[0].id.0, "added");
    let file = cache_file(&paths);
    let bytes = fs::read(&file).unwrap();
    fs::remove_dir(tree.0.join("cars")).unwrap();
    assert!(matches!(
        finished(&scanner.rescan()),
        Outcome::Failed(Problem::Missing)
    ));
    assert_eq!(scanner.completed().unwrap(), refreshed);
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[test]
fn incompatible_corrupt_and_foreign_caches_are_misses() {
    let tree = Tree::new();
    let other = Tree::new();
    let sandbox = Tree::new();
    let paths = locations(&sandbox);
    tree.dir("cars/local");
    other.dir("cars/foreign");
    let scanner = Scanner::new(tree.0.clone(), &paths).unwrap();
    let local = completed(&scanner.startup(), true);
    let file = cache_file(&paths);
    let original = fs::read(&file).unwrap();
    for offset in [0, original.len() - 1] {
        let mut bytes = original.clone();
        bytes[offset] ^= 1;
        fs::write(&file, bytes).unwrap();
        assert_eq!(completed(&scanner.startup(), true), local);
    }
    let mut forged = original.clone();
    let body = b"CM-INDEX-1\n".len() + 64;
    let offset = forged[body..]
        .windows(5)
        .position(|part| part == b"local")
        .unwrap();
    let offset = body + offset;
    forged[offset..offset + 5].copy_from_slice(b"../ab");
    let digest = Sha256::digest(&forged[body..]);
    forged[body - 32..body].copy_from_slice(&digest);
    fs::write(&file, forged).unwrap();
    assert_eq!(completed(&scanner.startup(), true), local);
    fs::File::create(&file).unwrap().set_len(9 << 20).unwrap();
    assert_eq!(completed(&scanner.startup(), true), local);
    let second = Scanner::new(other.0.clone(), &paths).unwrap();
    let foreign = completed(&second.startup(), true);
    assert_ne!(local, foreign);
    let other_file = fs::read_dir(&paths.cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path != &file)
        .unwrap();
    fs::copy(other_file, file).unwrap();
    assert_eq!(completed(&scanner.startup(), true), local);
}

#[test]
fn cache_links_and_source_overlap_are_never_written() {
    let tree = Tree::new();
    let sandbox = Tree::new();
    let paths = locations(&sandbox);
    let scanner = Scanner::new(tree.0.clone(), &paths).unwrap();
    let index = completed(&scanner.startup(), true);
    let file = cache_file(&paths);
    let target = tree.0.join("sentinel");
    fs::write(&target, b"unchanged").unwrap();
    let before = state(&tree.0);
    fs::remove_file(&file).unwrap();
    symlink(&target, &file).unwrap();
    assert_eq!(completed(&scanner.startup(), false), index);
    assert!(file.is_symlink());
    fs::remove_file(&file).unwrap();
    fs::hard_link(&target, &file).unwrap();
    assert_eq!(completed(&scanner.startup(), false), index);
    fs::remove_file(&file).unwrap();
    fs::remove_dir(&paths.cache).unwrap();
    symlink(&tree.0, &paths.cache).unwrap();
    assert_eq!(completed(&scanner.startup(), false), index);
    let overlap = Scanner::new(tree.0.clone(), &locations(&tree)).unwrap();
    assert_eq!(completed(&overlap.rescan(), false), index);
    assert_eq!(state(&tree.0), before);
}
