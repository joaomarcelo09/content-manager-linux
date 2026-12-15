#[path = "steam/configuration.rs"]
mod configuration;

use cm_adapters::steam::{native_roots, Native};
use cm_domain::discovery::{
    Discovery, DiscoveryError as Error, DiscoverySource as Source, SteamDiscovery,
};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str = "steamapps/appmanifest_244210.acf";
const FOLDERS: &str = "steamapps/libraryfolders.vdf";
const GAME: &str = "steamapps/common/Racing Game";

struct Tree(PathBuf);

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("cm-steam-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }

    fn library(&self, name: &str) -> PathBuf {
        let root = self.0.join(name);
        let game = root.join(GAME);
        fs::create_dir_all(game.join("content/cars")).unwrap();
        fs::create_dir_all(game.join("content/tracks")).unwrap();
        fs::write(game.join("acs.exe"), b"synthetic").unwrap();
        fs::write(root.join(MANIFEST), manifest("244210", "Racing Game")).unwrap();
        fs::write(root.join(FOLDERS), r#""LibraryFolders" {}"#).unwrap();
        root
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct RestorePermissions<'a>(&'a fs::File, fs::Permissions);

impl Drop for RestorePermissions<'_> {
    fn drop(&mut self) {
        self.0.set_permissions(self.1.clone()).unwrap();
    }
}

fn manifest(id: &str, name: &str) -> String {
    format!(r#""AppState" {{ "appid" "{id}" "installdir" "{name}" }}"#)
}

fn discover(root: &Path) -> Discovery {
    Native.discover(&[root.to_owned()], &[])
}

fn state(root: &Path) -> BTreeMap<PathBuf, (i64, i64, Vec<u8>)> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let metadata = path.symlink_metadata().unwrap();
        let bytes = if metadata.is_dir() {
            entries.extend(state(&path));
            Vec::new()
        } else if metadata.is_symlink() {
            fs::read_link(&path)
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec()
        } else {
            fs::read(&path).unwrap()
        };
        entries.insert(path, (metadata.mtime(), metadata.mtime_nsec(), bytes));
    }
    entries
}

#[test]
fn native_roots_and_mixed_libraries_preserve_choices_and_files() {
    let tree = Tree::new();
    let home = tree.0.join("Renée 42");
    let data = tree.0.join("Data Space");
    let roots = native_roots(&home, Some(&data)).unwrap();
    assert_eq!(roots[0], home.join(".local/share/Steam"));
    assert_eq!(roots[3], data.join("Steam"));
    let relative = native_roots(Path::new("relative"), None);
    assert_eq!(relative, Err(Error::UnsafePath));
    let default = tree.library("Renée 42/.local/share/Steam");
    fs::create_dir_all(home.join(".steam")).unwrap();
    symlink(&default, &roots[1]).unwrap();
    let extra = tree.library("Extra Library");
    let alias = tree.0.join("alias");
    symlink(&extra, &alias).unwrap();
    let stale = tree.library("stale");
    fs::remove_dir_all(stale.join(GAME)).unwrap();
    let folders = format!(
        r#"// synthetic
        "libraryfolders" {{
            "0" {{ "path" "{}" }}
            "1" {{ "path" "{}" "apps" {{ "244210" "123" }} }}
            "2" "{}"
            "3" "{}"
            "4" {{ "label" "missing path" }}
            "5" "{}"
        }}"#,
        default.display(),
        extra.display(),
        alias.display(),
        stale.display(),
        extra.display()
    );
    fs::write(default.join(FOLDERS), folders).unwrap();
    let before = state(&tree.0);
    let result = Native.discover(&roots[..2], &[extra.clone(), alias, stale]);
    assert_eq!(result.candidates, [default.join(GAME), extra.join(GAME)]);
    assert_eq!(result.issues.len(), 2);
    assert_eq!(result.issues[0].source, Source::Installation(3));
    assert_eq!(result.issues[0].error, Error::Missing);
    assert_eq!(result.issues[1].error, Error::Malformed);
    assert!(!format!("{:?}", result.issues).contains("Renée"));
    assert_eq!(state(&tree.0), before);
}

#[test]
fn unapproved_and_traversing_library_paths_are_never_followed() {
    let tree = Tree::new();
    let root = tree.library("main");
    let other = tree.library("other");
    let folders = format!(
        r#""libraryfolders" {{ "1" "{}" "2" "{}/../other" "3" "relative" }}"#,
        other.display(),
        root.display()
    );
    fs::write(root.join(FOLDERS), folders).unwrap();
    let result = discover(&root);
    assert_eq!(result.candidates, [root.join(GAME)]);
    assert_eq!(result.pending_libraries, [other]);
    assert_eq!(result.issues[0].error, Error::ApprovalRequired);
    assert_eq!(result.issues[1].error, Error::UnsafePath);
    assert_eq!(result.issues[2].error, Error::UnsafePath);
}

#[test]
fn invalid_manifest_identity_syntax_and_install_names_are_rejected() {
    let tree = Tree::new();
    let root = tree.library("main");
    for (text, error) in [
        (manifest("1", "Racing Game"), Error::WrongAppId),
        (manifest("244210", "/absolute"), Error::UnsafePath),
        (manifest("244210", "../escape"), Error::UnsafePath),
        (manifest("244210", ".."), Error::UnsafePath),
        (manifest("244210", r"C:\\game"), Error::UnsafePath),
        (manifest("244210", ""), Error::UnsafePath),
        (
            r#""AppState" { "appid" "244210" "AppID" "1" }"#.into(),
            Error::Malformed,
        ),
        (r#""AppState" { "appid" "244210""#.into(), Error::Malformed),
        (
            format!("{} junk", manifest("244210", "Racing Game")),
            Error::Malformed,
        ),
    ] {
        fs::write(root.join(MANIFEST), text).unwrap();
        let result = discover(&root);
        assert!(result.candidates.is_empty());
        assert_eq!(result.issues[0].source, Source::Manifest(0));
        assert_eq!(result.issues[0].error, error);
    }
}

#[test]
fn manual_and_manifest_validation_reject_incomplete_or_linked_content() {
    let tree = Tree::new();
    let root = tree.library("main");
    let other = tree.library("other");
    let game = root.join(GAME);
    assert_eq!(Native.validate_manual(&game), Ok(game.clone()));
    assert_eq!(Native.validate_manual(&root), Err(Error::Missing));
    let tracks = game.join("content/tracks");
    fs::remove_dir(&tracks).unwrap();
    assert_eq!(Native.validate_manual(&game), Err(Error::Missing));
    symlink(other.join(GAME).join("content/tracks"), tracks).unwrap();
    assert_eq!(Native.validate_manual(&game), Err(Error::UnsafePath));
    assert_eq!(discover(&root).issues[0].error, Error::UnsafePath);
    fs::remove_dir_all(&game).unwrap();
    symlink(other.join(GAME), &game).unwrap();
    assert_eq!(discover(&root).issues[0].error, Error::UnsafePath);
}

#[test]
fn required_content_directories_need_read_and_search_access() {
    let tree = Tree::new();
    let roots = [tree.library("main"), tree.library("healthy")];
    let game = roots[0].join(GAME);
    let healthy = roots[1].join(GAME);

    for name in ["content/cars", "content/tracks"] {
        let path = game.join(name);
        let marker = path.join("marker");
        fs::write(&marker, b"").unwrap();
        let directory = fs::File::open(&path).unwrap();
        let original = directory.metadata().unwrap().permissions();
        let _restore = RestorePermissions(&directory, original);

        for mode in [0o000, 0o100, 0o400, 0o500, 0o700] {
            let permissions = fs::Permissions::from_mode(mode);
            directory.set_permissions(permissions).unwrap();
            let accessible = fs::read_dir(&path).is_ok() && marker.metadata().is_ok();
            let manual = Native.validate_manual(&game);
            let result = Native.discover(&roots, &[]);
            if accessible {
                assert_eq!(manual, Ok(game.clone()), "{name} {mode:o}");
                assert_eq!(result.candidates, [game.clone(), healthy.clone()]);
                assert!(result.issues.is_empty());
            } else {
                assert_eq!(manual, Err(Error::Inaccessible), "{name} {mode:o}");
                assert_eq!(result.candidates, std::slice::from_ref(&healthy));
                assert_eq!(result.issues.len(), 1);
                assert_eq!(result.issues[0].source, Source::Installation(0));
                assert_eq!(result.issues[0].error, Error::Inaccessible);
            }
        }
    }
}

#[test]
fn missing_roots_links_and_special_files_are_isolated() {
    let tree = Tree::new();
    let root = tree.library("main");
    let other = tree.library("other");
    let file = root.join(MANIFEST);
    fs::remove_file(&file).unwrap();
    symlink(other.join(MANIFEST), &file).unwrap();
    assert_eq!(discover(&root).issues[0].error, Error::UnsafePath);
    fs::remove_file(&file).unwrap();
    let _socket = UnixListener::bind(&file).unwrap();
    let inaccessible = tree.0.join("loop");
    symlink(&inaccessible, &inaccessible).unwrap();
    let roots = [tree.0.join("absent"), root, inaccessible, other.clone()];
    let result = Native.discover(&roots, &[]);
    assert_eq!(result.issues[0].error, Error::Missing);
    assert_eq!(result.issues[1].error, Error::InvalidFileType);
    assert_eq!(result.issues[2].error, Error::Inaccessible);
    assert_eq!(result.candidates, [other.join(GAME)]);
}

#[test]
fn byte_and_depth_limits_apply_to_both_file_types() {
    let tree = Tree::new();
    let root = tree.library("main");
    for name in [MANIFEST, FOLDERS] {
        let file = fs::File::create(root.join(name)).unwrap();
        file.set_len(16 * 1024 * 1024 + 1).unwrap();
    }
    let result = discover(&root);
    assert!(result.candidates.is_empty());
    assert_eq!(result.issues.len(), 2);
    assert!(result.issues.iter().all(|i| i.error == Error::TooLarge));
    fs::write(root.join(MANIFEST), manifest("244210", "Racing Game")).unwrap();
    for depth in [64, 65] {
        let folders = format!(
            r#""libraryfolders" {{ "0" {{ "path" "{}" {} {}"#,
            root.display(),
            r#""nested" {"#.repeat(depth - 2),
            "}".repeat(depth)
        );
        fs::write(root.join(FOLDERS), folders).unwrap();
        let result = discover(&root);
        assert_eq!(result.candidates, [root.join(GAME)]);
        if depth == 64 {
            assert!(result.issues.is_empty());
        } else {
            assert_eq!(result.issues[0].error, Error::TooDeep);
        }
    }
}

#[test]
fn broken_metadata_does_not_hide_a_healthy_library() {
    let tree = Tree::new();
    let root = tree.library("main");
    let extra = tree.library("additional");
    fs::write(root.join(FOLDERS), [0xff]).unwrap();
    let result = discover(&root);
    assert_eq!(result.candidates, [root.join(GAME)]);
    assert_eq!(result.issues[0].source, Source::LibraryFolders);
    assert_eq!(result.issues[0].error, Error::Malformed);

    let folders = format!(r#""libraryfolders" {{ "1" "{}" }}"#, extra.display());
    fs::write(root.join(FOLDERS), folders).unwrap();
    fs::write(root.join(MANIFEST), "broken").unwrap();
    let result = Native.discover(&[root], std::slice::from_ref(&extra));
    assert_eq!(result.candidates, [extra.join(GAME)]);
    assert_eq!(result.issues[0].error, Error::Malformed);
}
