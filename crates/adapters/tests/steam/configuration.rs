use super::{manifest, state, Tree, GAME, MANIFEST};
use cm_adapters::steam::{Inspection, Native};
use cm_domain::configuration::{Compatibility, ConfigurationError as Error, MutationReadiness};
use cm_domain::discovery::{DiscoveryError, SteamDiscovery};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

const DATA: &str = "steamapps/compatdata/244210";
const USERS: &str = "steamapps/compatdata/244210/pfx/drive_c/users";

fn inspect(library: &Path) -> Inspection {
    Native.inspect_configuration(&library.join(GAME), library, &[])
}

fn documents(library: &Path, user: &str) -> PathBuf {
    let path = library.join(USERS).join(user).join("Documents");
    fs::create_dir_all(path.join("Assetto Corsa")).unwrap();
    path
}

fn blocked(inspection: Inspection, error: Error) {
    assert_eq!(inspection.configuration(), Err(&error));
    assert_eq!(inspection.mutation(None), MutationReadiness::Blocked);
    assert!(inspection.confirm().is_err());
}

#[test]
fn selection_and_consent_are_bound_to_the_manifest_and_installation() {
    let tree = Tree::new();
    let first = tree.library("first");
    let second = tree.library("second");
    documents(&first, "Player");
    let docs = documents(&second, "Zoë Racing");
    fs::write(second.join(DATA).join("version"), "test-build\n").unwrap();
    let before = state(&tree.0);
    let selected = Native.discover(std::slice::from_ref(&second), &[]);
    let result = Native.inspect_configuration(&selected.candidates[0], &second, &[]);
    assert_eq!(result.compatibility, Compatibility::Unknown);
    assert_eq!(result.prefix_version.as_deref(), Some("test-build"));
    let configuration = result.configuration().unwrap();
    assert_eq!(configuration.installation, second.join(GAME));
    assert_eq!(configuration.prefix, second.join(DATA).join("pfx"));
    assert_eq!(configuration.documents, docs);
    assert_eq!(configuration.directory, docs.join("Assetto Corsa"));
    assert_eq!(result.mutation(None), MutationReadiness::ConsentRequired);
    let consent = result.confirm().unwrap();
    assert_eq!(
        inspect(&second).mutation(Some(&consent)),
        MutationReadiness::Confirmed
    );
    assert_eq!(
        inspect(&first).mutation(Some(&consent)),
        MutationReadiness::ConsentRequired
    );
    let manual = Native.validate_manual(&first.join(GAME)).unwrap();
    blocked(
        Native.inspect_configuration(&manual, &second, &[]),
        Error::Unassociated,
    );
    assert_eq!(state(&tree.0), before);
    fs::rename(second.join(GAME), second.join("old")).unwrap();
    fs::rename(first.join(GAME), second.join(GAME)).unwrap();
    assert_eq!(
        inspect(&second).mutation(Some(&consent)),
        MutationReadiness::ConsentRequired
    );
    fs::write(second.join(MANIFEST), manifest("1", "Racing Game")).unwrap();
    blocked(
        inspect(&second),
        Error::Inspection(DiscoveryError::WrongAppId),
    );
}

#[test]
fn missing_prefix_keeps_browsing_available_and_never_falls_back() {
    let tree = Tree::new();
    let library = tree.library("selected");
    documents(&tree.library("other"), "Player");
    let before = state(&tree.0);
    let result = inspect(&library);
    assert_eq!(result.browsable_installation, Some(library.join(GAME)));
    assert_eq!(result.compatibility, Compatibility::Unknown);
    assert_eq!(result.prefix_version, None);
    let error = result.configuration().unwrap_err();
    assert!(error.guidance().unwrap().contains("Steam"));
    blocked(result, Error::MissingPrefix);
    assert_eq!(before, state(&tree.0));
}

#[test]
fn missing_and_ambiguous_user_layouts_stay_read_only() {
    let tree = Tree::new();
    let library = tree.library("selected");
    let users = library.join(USERS);
    fs::create_dir_all(&users).unwrap();
    blocked(inspect(&library), Error::MissingUser);
    fs::create_dir(users.join("one")).unwrap();
    blocked(inspect(&library), Error::MissingDocuments);
    fs::create_dir(users.join("one/Documents")).unwrap();
    blocked(inspect(&library), Error::MissingConfiguration);
    documents(&library, "two");
    let before = state(&tree.0);
    blocked(inspect(&library), Error::AmbiguousUsers);
    assert_eq!(state(&tree.0), before);
}

#[test]
fn relocated_documents_require_inspection_scope_and_fresh_consent() {
    let tree = Tree::new();
    let library = tree.library("selected");
    let home = library.join(USERS).join("local");
    fs::create_dir_all(&home).unwrap();
    let link = home.join("Documents");
    let external = tree.0.join("external");
    let first = external.join("first");
    let second = external.join("second");
    fs::create_dir_all(first.join("Assetto Corsa")).unwrap();
    fs::create_dir_all(second.join("Assetto Corsa")).unwrap();
    symlink(&first, &link).unwrap();
    let before = state(&tree.0);
    blocked(inspect(&library), Error::OutsideApprovedRoots);
    let approved = [external];
    let resolve = || Native.inspect_configuration(&library.join(GAME), &library, &approved);
    let result = resolve();
    assert_eq!(result.configuration().unwrap().documents, first);
    assert_eq!(result.mutation(None), MutationReadiness::ConsentRequired);
    let consent = result.confirm().unwrap();
    assert_eq!(
        resolve().mutation(Some(&consent)),
        MutationReadiness::Confirmed
    );
    assert_eq!(before, state(&tree.0));
    fs::remove_file(&link).unwrap();
    symlink(&second, &link).unwrap();
    assert_eq!(
        resolve().mutation(Some(&consent)),
        MutationReadiness::ConsentRequired
    );
    let consent = resolve().confirm().unwrap();
    let directory = second.join("Assetto Corsa");
    fs::remove_dir(&directory).unwrap();
    fs::create_dir(&directory).unwrap();
    assert_eq!(
        resolve().mutation(Some(&consent)),
        MutationReadiness::ConsentRequired
    );
}

#[test]
fn relative_links_share_a_single_budget_and_detect_cycles() {
    let tree = Tree::new();
    let library = tree.library("selected");
    let home = library.join(USERS).join("racer");
    fs::create_dir_all(home.join("31/settings")).unwrap();
    symlink("1", home.join("Documents")).unwrap();
    for index in 1..31 {
        symlink((index + 1).to_string(), home.join(index.to_string())).unwrap();
    }
    let link = home.join("31/Assetto Corsa");
    symlink("settings", &link).unwrap();
    assert_eq!(
        inspect(&library).configuration().unwrap().directory,
        home.join("31/settings")
    );
    fs::remove_file(&link).unwrap();
    symlink("extra", &link).unwrap();
    symlink("settings", home.join("31/extra")).unwrap();
    blocked(inspect(&library), Error::TooManyLinks);
    fs::remove_file(home.join("2")).unwrap();
    symlink("1", home.join("2")).unwrap();
    blocked(inspect(&library), Error::LinkCycle);
}

#[test]
fn permissions_and_escaping_targets_fail_closed() {
    let tree = Tree::new();
    let library = tree.library("selected");
    let docs = documents(&library, "racer");
    let directory = docs.join("Assetto Corsa");
    for mode in [0o000, 0o555, 0o666] {
        fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).unwrap();
        blocked(
            inspect(&library),
            Error::Inspection(DiscoveryError::Inaccessible),
        );
    }
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    fs::remove_dir(&directory).unwrap();
    symlink("../../../../../outside", &directory).unwrap();
    blocked(inspect(&library), Error::OutsideApprovedRoots);
    fs::remove_file(&directory).unwrap();
    symlink("absent", &directory).unwrap();
    blocked(inspect(&library), Error::MissingConfiguration);
}

#[test]
fn approved_roots_do_not_authorize_linked_destinations_elsewhere() {
    let tree = Tree::new();
    let library = tree.library("selected");
    let home = library.join(USERS).join("local");
    fs::create_dir_all(&home).unwrap();
    let approved = tree.0.join("approved");
    fs::create_dir(&approved).unwrap();
    let outside = tree.0.join("outside");
    fs::create_dir_all(outside.join("Assetto Corsa")).unwrap();
    symlink(&outside, approved.join("redirect")).unwrap();
    symlink(approved.join("redirect"), home.join("Documents")).unwrap();
    let before = state(&tree.0);
    blocked(
        Native.inspect_configuration(&library.join(GAME), &library, &[approved]),
        Error::OutsideApprovedRoots,
    );
    assert_eq!(state(&tree.0), before);
}

#[test]
fn proton_public_documents_never_serves_as_the_player_profile() {
    let tree = Tree::new();
    let library = tree.library("selected");
    fs::create_dir_all(library.join(USERS).join("Public/Documents")).unwrap();
    blocked(inspect(&library), Error::MissingUser);
    let expected = documents(&library, "steamuser");
    assert_eq!(
        inspect(&library).configuration().unwrap().documents,
        expected
    );
    documents(&library, "second");
    blocked(inspect(&library), Error::AmbiguousUsers);
}
