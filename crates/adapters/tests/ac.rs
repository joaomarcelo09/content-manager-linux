use cm_adapters::ac::ContentRoot;
use cm_domain::content::{
    CarId, ContentIndex, ContentIndexer, LayoutKind, Problem, Source, TrackId, Warning,
};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Tree(PathBuf);

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("cm-ac-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let tree = Self(root.canonicalize().unwrap());
        tree.dir("cars");
        tree.dir("tracks");
        tree
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn index(&self) -> ContentIndex {
        ContentRoot::open(&self.0).unwrap().index()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn state(root: &Path) -> BTreeMap<PathBuf, (i64, i64, Vec<u8>)> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let metadata = path.symlink_metadata().unwrap();
        let bytes = if metadata.is_dir() {
            entries.extend(state(&path));
            Vec::new()
        } else {
            fs::read(&path).unwrap()
        };
        entries.insert(path, (metadata.mtime(), metadata.mtime_nsec(), bytes));
    }
    entries
}

fn warning(problem: Problem) -> [Warning; 1] {
    [Warning {
        source: Source::Metadata,
        problem,
    }]
}

#[test]
fn mixed_library_is_ordered_parent_scoped_and_read_only() {
    let tree = Tree::new();
    for car in ["β", "a"] {
        tree.write(&format!("cars/{car}/ui/ui_car.json"), r#"{"name":"同名"}"#);
        tree.write(
            &format!("cars/{car}/skins/red/ui_skin.json"),
            r#"{"skinname":"<red>","car":"other","path":"../../other"}"#,
        );
    }
    tree.dir("cars/a/skins/blue");
    tree.write("tracks/solo/ui/ui_track.json", r#"{"name":"Circuit"}"#);
    for folder in ["", "default/", "east/"] {
        tree.write(
            &format!("tracks/mixed/ui/{folder}ui_track.json"),
            r#"{"name":"Circuit"}"#,
        );
    }
    tree.dir("tracks/two/ui/west");
    tree.dir("tracks/two/ui/east");
    let before = state(&tree.0);
    let index = tree.index();
    assert_eq!(index, tree.index());
    assert_eq!(before, state(&tree.0));
    assert!(index.warnings.is_empty());
    assert_eq!(index.cars.len(), 2);
    let a = &index.cars[0];
    let b = &index.cars[1];
    assert_eq!(a.id, CarId("a".into()));
    assert_eq!(b.id, CarId("β".into()));
    assert_eq!(a.name, "同名");
    assert_eq!(a.name, b.name);
    assert_eq!(a.skins.len(), 2);
    assert_eq!(b.skins.len(), 1);
    assert_eq!(a.skins[0].name, "blue");
    assert_eq!(a.skins[0].warnings, warning(Problem::Missing));
    assert_eq!(a.skins[1].id.folder, "red");
    assert_eq!(a.skins[1].name, "<red>");
    assert_eq!(a.skins[1].id.car, a.id);
    assert_eq!(b.skins[0].id.car, b.id);
    assert_ne!(a.skins[1].id, b.skins[0].id);

    assert_eq!(index.tracks.len(), 3);
    let mixed = &index.tracks[0];
    assert_eq!(mixed.id, TrackId("mixed".into()));
    assert_eq!(mixed.layouts.len(), 3);
    assert_eq!(mixed.layouts[0].id.kind, LayoutKind::Default);
    assert_eq!(
        mixed.layouts[1].id.kind,
        LayoutKind::Named("default".into())
    );
    for layout in &mixed.layouts {
        assert_eq!(layout.id.track, mixed.id);
        assert_eq!(layout.name, "Circuit");
    }
    let solo = &index.tracks[1];
    assert_eq!(solo.layouts.len(), 1);
    assert_eq!(solo.layouts[0].id.kind, LayoutKind::Default);
    let two = &index.tracks[2];
    assert_eq!(two.layouts.len(), 2);
    assert_eq!(two.layouts[0].name, "east");
    assert_eq!(two.layouts[0].warnings, warning(Problem::Missing));
    assert_ne!(mixed.layouts[2].id, two.layouts[0].id);
}

#[test]
fn metadata_limits_count_bytes_and_open_containers() {
    let tree = Tree::new();
    for (id, extra) in [("a", 0), ("b", 1)] {
        let mut bytes = br#"{"name":"ok"}"#.to_vec();
        bytes.resize(2 * 1024 * 1024 + extra, b' ');
        tree.write(&format!("cars/{id}/ui/ui_car.json"), bytes);
    }
    for (id, count) in [("c", 63), ("d", 64)] {
        let nested = format!("{}0{}", "[".repeat(count), "]".repeat(count));
        let json = format!(r#"{{"name":"ok","text":"\"[[[","data":{nested}}}"#);
        tree.write(&format!("cars/{id}/ui/ui_car.json"), json);
    }
    let cars = tree.index().cars;
    assert_eq!(cars[0].name, "ok");
    assert_eq!(cars[1].warnings, warning(Problem::TooLarge));
    assert_eq!(cars[1].name, "b");
    assert_eq!(cars[2].name, "ok");
    assert_eq!(cars[3].warnings, warning(Problem::TooDeep));
}

#[test]
fn broken_metadata_is_local_and_does_not_change_identity() {
    let tree = Tree::new();
    tree.dir("cars/a");
    tree.write("cars/b/ui/ui_car.json", [0xff]);
    tree.write("cars/c/ui/ui_car.json", r#"{"name":" "}"#);
    tree.write("tracks/bad/ui/ui_track.json", "{");
    tree.write("tracks/good/ui/ui_track.json", r#"{"name":"Good"}"#);
    let index = tree.index();
    assert_eq!(index.cars[0].warnings, warning(Problem::Missing));
    assert_eq!(index.cars[1].warnings, warning(Problem::Malformed));
    assert_eq!(index.cars[2].warnings, warning(Problem::MissingName));
    let bad = &index.tracks[0].layouts[0];
    assert_eq!(bad.name, "bad");
    assert_eq!(bad.warnings, warning(Problem::Malformed));
    assert_eq!(index.tracks[1].name, "Good");
    tree.write("tracks/bad/ui/ui_track.json", r#"{"name":"New"}"#);
    assert_eq!(tree.index().tracks[0].layouts[0].id, bad.id);
}

#[test]
fn root_rejects_traversal_and_links_and_pins_validated_directories() {
    let tree = Tree::new();
    let other = Tree::new();
    for path in [
        Path::new("/"),
        Path::new("content"),
        &tree.0.join("cars/.."),
    ] {
        assert_eq!(ContentRoot::open(path).err(), Some(Problem::UnsafePath));
    }
    let alias = other.0.join("alias");
    symlink(&tree.0, &alias).unwrap();
    assert_eq!(ContentRoot::open(&alias).err(), Some(Problem::UnsafePath));
    tree.dir("cars/original");
    other.dir("cars/foreign");
    let root = ContentRoot::open(&tree.0).unwrap();
    let cars = tree.0.join("cars");
    fs::rename(&cars, tree.0.join("saved")).unwrap();
    symlink(other.0.join("cars"), &cars).unwrap();
    assert_eq!(ContentRoot::open(&tree.0).err(), Some(Problem::UnsafePath));
    assert_eq!(root.index().cars[0].name, "original");
}

#[test]
fn invalid_entries_links_and_special_files_are_isolated() {
    let tree = Tree::new();
    let other = Tree::new();
    other.write("outside", r#"{"name":"foreign"}"#);
    let outside = other.0.join("outside");
    symlink(&other.0, tree.0.join("cars/linked")).unwrap();
    tree.dir("cars/bad\\name");
    fs::create_dir(tree.0.join("cars").join(OsStr::from_bytes(&[0xff]))).unwrap();
    symlink(&outside, tree.dir("cars/a/ui").join("ui_car.json")).unwrap();
    fs::hard_link(&outside, tree.dir("cars/b/ui").join("ui_car.json")).unwrap();
    let _socket = UnixListener::bind(tree.dir("cars/c/ui").join("ui_car.json")).unwrap();
    tree.write(
        "cars/d/ui/ui_car.json",
        r#"{"name":"safe","include":"../../outside","url":"https://invalid.example"}"#,
    );
    symlink(&other.0, tree.dir("cars/d/skins").join("escape")).unwrap();
    symlink(&other.0, tree.dir("tracks/a/ui").join("escape")).unwrap();
    let index = tree.index();
    assert_eq!(index.warnings.len(), 3);
    for issue in &index.warnings {
        assert_eq!(issue.source, Source::Cars);
        assert_eq!(issue.problem, Problem::UnsafePath);
    }
    assert_eq!(index.cars.len(), 4);
    assert_eq!(index.cars[0].warnings, warning(Problem::UnsafePath));
    assert_eq!(index.cars[1].warnings, warning(Problem::UnsafePath));
    assert_eq!(index.cars[2].warnings, warning(Problem::InvalidFileType));
    assert_eq!(index.cars[3].name, "safe");
    assert!(index.cars[3].skins.is_empty());
    assert_eq!(index.cars[3].warnings[0].source, Source::Skins);
    assert_eq!(index.tracks[0].warnings[0].source, Source::Layouts);
    assert!(!format!("{index:?}").contains("foreign"));
    assert!(!format!("{index:?}").contains(tree.0.to_str().unwrap()));
}

#[test]
fn inaccessible_metadata_does_not_hide_siblings() {
    let tree = Tree::new();
    tree.write("cars/a/ui/ui_car.json", r#"{"name":"First"}"#);
    tree.write("cars/b/ui/ui_car.json", r#"{"name":"Second"}"#);
    let path = tree.0.join("cars/a/ui/ui_car.json");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let accessible = fs::File::open(&path).is_ok();
    let cars = tree.index().cars;
    assert_eq!(cars[1].name, "Second");
    if accessible {
        assert_eq!(cars[0].name, "First");
    } else {
        assert_eq!(cars[0].name, "a");
        assert_eq!(cars[0].warnings, warning(Problem::Inaccessible));
    }
}

#[path = "ac/scan.rs"]
mod scan;

#[path = "ac/preview.rs"]
mod preview;
