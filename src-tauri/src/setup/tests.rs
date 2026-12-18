use super::*;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicUsize, Ordering};

const GAME: &str = "steamapps/common/Racing";
const USERS: &str = "steamapps/compatdata/244210/pfx/drive_c/users";

struct Tree(PathBuf);

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("cm-setup-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }

    fn start(&self) -> Setup {
        let locations = Locations {
            config: self.0.join("config/content-manager-linux"),
            cache: self.0.join("cache/content-manager-linux"),
            data: self.0.join("data/content-manager-linux"),
            state: self.0.join("state/content-manager-linux"),
        };
        Setup::start(locations, vec![self.0.join("a"), self.0.join("b")])
    }

    fn library(&self, name: &str) -> PathBuf {
        let root = self.0.join(name);
        let game = root.join(GAME);
        fs::create_dir_all(game.join("content/cars/shared")).unwrap();
        fs::create_dir_all(game.join("content/tracks/shared")).unwrap();
        fs::write(game.join("acs.exe"), b"synthetic").unwrap();
        fs::write(
            root.join("steamapps/appmanifest_244210.acf"),
            r#""AppState" { "appid" "244210" "installdir" "Racing" }"#,
        )
        .unwrap();
        root
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn request(setup: &Setup, action: Action) -> Request {
    Request {
        _version: 1,
        revision: setup.view.revision.clone(),
        action,
    }
}

fn apply(setup: &mut Setup, action: Action) {
    setup.apply(request(setup, action)).unwrap();
}

#[test]
fn manual_validation_precedes_persistence_and_restart_rechecks_identity() {
    let tree = Tree::new();
    let mut setup = tree.start();
    assert!(setup.view.candidates.is_empty());
    apply(
        &mut setup,
        Action::Manual {
            path: "relative".into(),
        },
    );
    assert_eq!(settings::load(&setup.locations), Err(Problem::Missing));
    let game = tree.library("manual").join(GAME);
    apply(
        &mut setup,
        Action::Manual {
            path: game.display().to_string(),
        },
    );
    assert!(setup.view.saved);
    assert_eq!(tree.start().view.selected.as_ref(), Some(&game));
    fs::rename(&game, tree.0.join("old")).unwrap();
    tree.library("manual");
    assert!(tree.start().view.selected.is_none());
    assert!(!setup.revalidate());
    assert!(setup.content().is_none());
}

#[test]
fn choices_switch_and_removed_selection_never_silently_falls_back() {
    let tree = Tree::new();
    let a = tree.library("a");
    let b = tree.library("b");
    let mut setup = tree.start();
    assert!(setup.selected.is_none());
    assert_eq!(setup.view.candidates.len(), 2);
    apply(&mut setup, Action::Select { index: 0 });
    assert_eq!(setup.view.selected, Some(a.join(GAME)));
    assert!(setup
        .view
        .readiness
        .guidance
        .unwrap()
        .contains("prefix missing"));
    let epoch = setup.view.epoch;
    apply(&mut setup, Action::Select { index: 1 });
    assert_ne!(setup.view.epoch, epoch);
    assert_eq!(tree.start().view.selected, Some(b.join(GAME)));
    fs::remove_dir_all(b).unwrap();
    assert!(tree.start().view.selected.is_none());
}

#[test]
fn hidden_installation_requires_explicit_selection() {
    for name in [
        OsStr::from_bytes(b"hidden-\xff"),
        OsStr::new("hidden-\u{202e}"),
    ] {
        let tree = Tree::new();
        let game = tree.library("a").join(GAME);
        let b = tree.library("b");
        let hidden = tree.0.join(name);
        fs::rename(&b, &hidden).unwrap();
        symlink(&hidden, &b).unwrap();

        let mut setup = tree.start();
        let discovered = Native.discover(&setup.roots, &[]);
        assert_eq!(discovered.candidates.len(), 2);
        assert!(discovered.candidates.contains(&hidden.join(GAME)));
        assert!(setup.view.incomplete);
        assert_eq!(setup.view.candidates, vec![game.clone()]);
        assert!(setup.selected.is_none());
        assert_eq!(settings::load(&setup.locations), Err(Problem::Missing));

        apply(&mut setup, Action::Discover {});
        assert!(setup.selected.is_none());
        assert_eq!(settings::load(&setup.locations), Err(Problem::Missing));
        apply(&mut setup, Action::Select { index: 0 });
        assert_eq!(setup.view.selected.as_ref(), Some(&game));
        assert!(setup.view.saved);
        assert_eq!(tree.start().view.selected, Some(game));
    }
}

#[test]
fn single_visible_installation_is_selected_and_saved() {
    let tree = Tree::new();
    let game = tree.library("a").join(GAME);
    let setup = tree.start();
    assert_eq!(setup.view.selected, Some(game));
    assert!(setup.view.saved);
}

#[test]
fn unapproved_library_is_only_checked_on_request() {
    let tree = Tree::new();
    let a = tree.library("a");
    let extra = tree.library("extra");
    fs::write(
        a.join("steamapps/libraryfolders.vdf"),
        format!(r#""libraryfolders" {{ "1" "{}" }}"#, extra.display()),
    )
    .unwrap();
    let mut setup = tree.start();
    assert_eq!(setup.view.selected, Some(a.join(GAME)));
    assert_eq!(setup.view.libraries, vec![extra.clone()]);
    assert_eq!(setup.view.candidates.len(), 1);
    apply(&mut setup, Action::Library { index: 0 });
    assert!(setup.view.candidates.contains(&extra.join(GAME)));
}

#[test]
fn corrupt_oversized_and_linked_settings_leave_game_files_alone() {
    let tree = Tree::new();
    let game = tree.library("a").join(GAME);
    let setup = tree.start();
    let path = setup.locations.config.join("installation.json");
    for bytes in [b"{".to_vec(), vec![0; 20_000], br#"{"version":2}"#.to_vec()] {
        fs::write(&path, bytes).unwrap();
        let mut recovered = tree.start();
        assert!(recovered.view.notice.is_some());
        apply(&mut recovered, Action::Select { index: 0 });
        assert!(recovered.view.saved);
    }
    fs::remove_file(&path).unwrap();
    symlink(game.join("acs.exe"), &path).unwrap();
    let mut blocked = tree.start();
    apply(&mut blocked, Action::Select { index: 0 });
    assert!(!blocked.view.saved);
    assert_eq!(fs::read(game.join("acs.exe")).unwrap(), b"synthetic");
    assert!(path.is_symlink());
}

#[test]
fn external_review_requires_fresh_identity_and_cannot_be_replayed() {
    let tree = Tree::new();
    let users = tree.library("a").join(USERS);
    let docs = tree.0.join("external");
    let config = docs.join("Assetto Corsa");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(users.join("one")).unwrap();
    symlink(&docs, users.join("one/Documents")).unwrap();
    let mut setup = tree.start();
    assert_eq!(setup.view.readiness.pending_root.as_ref(), Some(&docs));
    assert!(setup.review.is_none());
    apply(&mut setup, Action::Inspect {});
    assert_eq!(setup.view.readiness.destination.as_ref(), Some(&config));
    let stale = request(&setup, Action::Confirm {});
    fs::rename(&config, docs.join("old")).unwrap();
    fs::create_dir(&config).unwrap();
    apply(&mut setup, Action::Confirm {});
    assert!(!setup.view.readiness.confirmed);
    assert_eq!(setup.apply(stale), Err(Error::Stale));
    apply(&mut setup, Action::Confirm {});
    assert!(setup.view.readiness.confirmed);
    assert!(!tree.start().view.readiness.confirmed);
    setup.refresh();
    assert!(setup.view.readiness.confirmed);
    fs::rename(&config, docs.join("new")).unwrap();
    symlink(tree.0.join("redirect"), &config).unwrap();
    setup.refresh();
    assert!(!setup.view.readiness.confirmed);
    assert!(setup.view.readiness.pending_root.is_some());
    fs::create_dir_all(users.join("two/Documents")).unwrap();
    setup.refresh();
    assert!(setup
        .view
        .readiness
        .guidance
        .unwrap()
        .contains("Several users"));
}
#[test]
fn remembers_only_matching_proton_directories() {
    let tree = Tree::new();
    let cfg = tree
        .library("a")
        .join(USERS)
        .join("one/Documents/Assetto Corsa/cfg");
    fs::create_dir_all(&cfg).unwrap();
    let mut setup = tree.start();
    assert!(!setup.view.readiness.confirmed);
    apply(&mut setup, Action::Confirm {});
    let mut reopened = tree.start();
    assert!(reopened.view.readiness.confirmed && reopened.confirmed_directory(&cfg));
    fs::rename(&cfg, cfg.with_file_name("previous")).unwrap();
    fs::create_dir(&cfg).unwrap();
    assert!(!reopened.confirmed_directory(&cfg));
    reopened.check_approval();
    assert!(!reopened.view.readiness.confirmed);
    assert!(!tree.start().view.readiness.confirmed);
}
