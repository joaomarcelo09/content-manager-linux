use super::*;
use crate::library::{scan_event, Phase};
use cm_domain::content::{Car, CarId, ContentIndex};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use tauri::ipc::InvokeBody;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cm-report-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn retained_events_preview_and_saved_report_only_contain_closed_fields() {
    let library = Library::new();
    let diagnostics = &library.diagnostics;
    let input = InvokeBody::Json(json!({
        "version": 1,
        "revision": "ACCOUNT_SENTINEL",
        "action": {
            "kind": "manual",
            "path": "/home/USER_SENTINEL",
            "error": {"nested": [{"credential": "CREDENTIAL_SENTINEL"}]}
        }
    }));
    assert!(matches!(
        library.setup_request(&input),
        Err(Error::InvalidRequest)
    ));
    let index = ContentIndex {
        cars: vec![Car {
            id: CarId("CONTENT_SENTINEL".into()),
            name: "MACHINE_SENTINEL".into(),
            skins: vec![],
            warnings: vec![],
        }],
        tracks: vec![],
        warnings: vec![],
    };
    diagnostics.record(scan_event(Phase::Ready, Some(&index), true));
    assert_eq!(
        diagnostics.setup_result(Err(Error::Stale)),
        Err(Error::Stale)
    );
    diagnostics.record(Event::Status {
        code: StatusCode::LocationsUnavailable,
    });
    let golden = json!([
        {"category":"unknown"},
        {"category":"scan","code":"ready","cars":1,"tracks":0,"warnings":0,"persisted":true},
        {"category":"setup","code":"stale"},
        {"category":"status","code":"locationsUnavailable"}
    ]);
    let retained: Vec<Value> = diagnostics
        .history
        .lock()
        .unwrap()
        .events
        .iter()
        .map(|event| serde_json::from_str(event).unwrap())
        .collect();
    assert_eq!(json!(retained), golden);
    let preview = diagnostics.snapshot().unwrap();
    assert!(!preview.report.contains("SENTINEL"));
    assert_eq!(
        serde_json::from_str::<Value>(&preview.report).unwrap(),
        json!({"version":1,"truncated":false,"events":golden})
    );
    diagnostics.record(Event::Unknown);
    let folder = Folder::new("golden");
    let path = folder.0.join("report.json");
    let report = diagnostics.report(preview.revision).unwrap();
    assert_eq!(
        save::write(Some(path.clone()), &report),
        Ok(save::Outcome::Saved)
    );
    assert_eq!(fs::read(&path).unwrap(), preview.report.as_bytes());
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    diagnostics.snapshot().unwrap();
    assert_eq!(diagnostics.report(preview.revision), Err(Error::Stale));
}

fn scan(cars: usize) -> Event {
    Event::Scan {
        code: ScanCode::Ready,
        cars,
        tracks: 0,
        warnings: 0,
        persisted: true,
    }
}

#[test]
fn byte_limits_include_separators_and_envelope_and_drop_whole_oldest_events() {
    for limit in [EXPORT, RETENTION] {
        let diagnostics = Diagnostics::default();
        let item = serde_json::to_string(&scan(1)).unwrap().len() + SEPARATOR.len();
        let available = limit - COMPLETE.len() - END.len() + SEPARATOR.len();
        let count = available / item;
        let extra = available % item;
        for index in 0..count {
            diagnostics.record(scan(if index < extra { 10 } else { 1 }));
        }
        assert_eq!(diagnostics.history.lock().unwrap().size(), limit);
        if limit == EXPORT {
            assert_eq!(diagnostics.snapshot().unwrap().report.len(), EXPORT);
        }
        diagnostics.record(Event::Unknown);
        let history = diagnostics.history.lock().unwrap().clone();
        assert!(history.size() <= RETENTION);
        if limit == RETENTION {
            assert!(history.truncated);
            assert_eq!(history.events.len(), count);
        }
        let preview = diagnostics.snapshot().unwrap();
        assert!(preview.report.len() <= EXPORT);
        let parsed: Value = serde_json::from_str(&preview.report).unwrap();
        assert_eq!(parsed["truncated"], true);
        let events = parsed["events"].as_array().unwrap();
        assert_eq!(events.last().unwrap(), &json!({"category":"unknown"}));
        assert!(events.len() < count + 1);
    }
}

#[test]
fn count_bound_and_contention_do_not_break_service_results() {
    let diagnostics = Diagnostics::default();
    for _ in 0..=MAX_EVENTS {
        diagnostics.record(Event::Unknown);
    }
    let history = diagnostics.history.lock().unwrap();
    assert!(history.truncated);
    assert_eq!(history.events.len(), MAX_EVENTS);
    assert_eq!(diagnostics.setup_result(Ok(SetupCode::Selected)), Ok(()));
    assert_eq!(diagnostics.setup_result(Err(Error::Busy)), Err(Error::Busy));
}

#[test]
fn export_requires_a_current_preview_and_rejects_extra_input() {
    let diagnostics = Diagnostics::default();
    assert_eq!(diagnostics.report(1), Err(Error::Stale));
    for body in [
        json!({"version":1}),
        json!({"version":2,"revision":1}),
        json!({"version":1,"revision":1,"path":"/fixture"}),
        json!({"version":1,"revision":1,"report":"SENTINEL"}),
    ] {
        assert!(payload::<ExportRequest>(&InvokeBody::Json(body)).is_err());
    }
    let guard = save::Guard::begin(diagnostics.saving.clone()).unwrap();
    assert!(matches!(
        save::Guard::begin(diagnostics.saving.clone()),
        Err(Error::Busy)
    ));
    drop(guard);
    assert!(save::Guard::begin(diagnostics.saving.clone()).is_ok());
}

#[test]
fn cancellation_and_unsafe_destinations_leave_no_files_or_replacements() {
    let folder = Folder::new("cancel");
    let root = &folder.0;
    let preview = Diagnostics::default().snapshot().unwrap();
    assert_eq!(
        save::write(None, &preview.report),
        Ok(save::Outcome::Cancelled)
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    fs::write(root.join("existing"), b"untouched").unwrap();
    symlink(root.join("existing"), root.join("link")).unwrap();
    symlink(root.join("new"), root.join("dangling")).unwrap();
    symlink(root, root.join("alias")).unwrap();
    let _socket = UnixListener::bind(root.join("socket")).unwrap();
    for name in [
        "existing",
        "link",
        "dangling",
        "alias/new",
        "socket",
        "missing/new",
    ] {
        assert_eq!(
            save::write(Some(root.join(name)), &preview.report),
            Err(Error::Unavailable)
        );
    }
    assert_eq!(fs::read(root.join("existing")).unwrap(), b"untouched");
    assert!(!root.join("new").exists());
    assert_eq!(fs::read_dir(root).unwrap().count(), 5);
}
