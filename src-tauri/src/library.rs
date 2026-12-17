pub(crate) mod drive;
use crate::diagnostics::{Diagnostics, Event as Diagnostic, ScanCode, SetupCode};
use crate::setup::{self, Setup};
use cm_adapters::ac::{preview, scan};
use cm_domain::content::ContentIndex;
use cm_domain::Locations;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, State};

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Error {
    InvalidRequest,
    Unavailable,
    Stale,
    Busy,
    Missing,
    Invalid,
}

pub(crate) fn payload<T: DeserializeOwned>(body: &InvokeBody) -> Result<T, Error> {
    let InvokeBody::Json(value) = body else {
        return Err(Error::InvalidRequest);
    };
    if !value.is_object() || value["version"].as_u64() != Some(1) {
        return Err(Error::InvalidRequest);
    }
    T::deserialize(value).map_err(|_| Error::InvalidRequest)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScanRequest {
    #[serde(rename = "version")]
    _version: u8,
    scan: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IndexRequest {
    #[serde(rename = "version")]
    _version: u8,
    generation: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PreviewRequest {
    #[serde(rename = "version")]
    _version: u8,
    generation: u32,
    item: Item,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Item {
    Car { row: usize },
    Skin { row: usize, child: usize },
    Track { row: usize },
    Layout { row: usize, child: usize },
}

impl Item {
    fn resolve(self, index: &ContentIndex) -> Option<preview::Item> {
        use preview::Item as Target;
        Some(match self {
            Self::Car { row } => Target::Car(index.cars.get(row)?.id.clone()),
            Self::Skin { row, child } => {
                Target::Skin(index.cars.get(row)?.skins.get(child)?.id.clone())
            }
            Self::Track { row } => Target::Track(index.tracks.get(row)?.id.clone()),
            Self::Layout { row, child } => {
                Target::Layout(index.tracks.get(row)?.layouts.get(child)?.id.clone())
            }
        })
    }
}

#[derive(Clone, Copy, Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Phase {
    Unconfigured,
    Scanning,
    Cached,
    Ready,
    Cancelled,
    Failed,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryChanged {
    version: u8,
}

const LIBRARY_CHANGED: LibraryChanged = LibraryChanged { version: 1 };

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Summary {
    phase: Phase,
    scan: u32,
    generation: u32,
    steps: usize,
    persisted: bool,
    available: bool,
}

struct Snapshot {
    index: Arc<ContentIndex>,
    previews: Option<preview::Previews>,
}

struct Session {
    summary: Summary,
    active: Option<scan::OperationId>,
    snapshot: Option<Arc<Snapshot>>,
}

impl Session {
    fn accepts(&self, scan: u32, id: scan::OperationId) -> bool {
        self.summary.scan == scan && self.active == Some(id)
    }

    fn snapshot(&self, generation: u32) -> Result<Arc<Snapshot>, Error> {
        if self.summary.generation != generation {
            return Err(Error::Stale);
        }
        self.snapshot.clone().ok_or(Error::Unavailable)
    }

    fn update(&mut self, id: scan::OperationId, phase: Phase, snapshot: Option<Snapshot>) {
        if self.active != Some(id) {
            return;
        }
        if let Some(snapshot) = snapshot {
            self.snapshot = Some(Arc::new(snapshot));
            self.summary.generation += 1;
        } else if self.summary.phase == Phase::Cached {
            self.snapshot = None;
            self.summary.generation += 1;
        }
        if phase != Phase::Cached {
            self.active = None;
        }
        self.summary.available = self.snapshot.is_some();
        self.summary.phase = phase;
    }
}

struct Installation {
    content: PathBuf,
    scanner: scan::Scanner,
}

fn installation() -> Result<Option<Installation>, Error> {
    #[cfg(feature = "synthetic-library")]
    {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .with_file_name("target")
            .join("jgt9");
        synthetic_installation(&root).map(Some)
    }
    #[cfg(not(feature = "synthetic-library"))]
    Ok(None)
}

#[cfg(any(test, feature = "synthetic-library"))]
fn synthetic_installation(root: &std::path::Path) -> Result<Installation, Error> {
    let locations = Locations {
        config: root.join("config"),
        data: root.join("data"),
        cache: root.join("cache/content-manager-linux"),
        state: root.join("state"),
    };
    open(root.join("content"), &locations)
}

fn open(content: PathBuf, locations: &Locations) -> Result<Installation, Error> {
    let scanner = scan::Scanner::new(content.clone(), locations).map_err(|_| Error::Unavailable)?;
    Ok(Installation { content, scanner })
}

#[derive(Serialize)]
pub(crate) struct Report {
    #[serde(flatten)]
    summary: Summary,
    setup: Option<setup::View>,
}

#[derive(Default)]
struct Desktop {
    setup: Option<Setup>,
    installation: Option<Installation>,
    epoch: u32,
    started: bool,
}

#[derive(Clone)]
pub(crate) struct Library {
    pub(crate) diagnostics: Diagnostics,
    desktop: Arc<Mutex<Desktop>>,
    session: Arc<Mutex<Session>>,
}

impl Library {
    pub(crate) fn new() -> Self {
        Self {
            diagnostics: Diagnostics::default(),
            desktop: Arc::default(),
            session: Arc::new(Mutex::new(Session {
                summary: Summary {
                    phase: Phase::Unconfigured,
                    scan: 0,
                    generation: 0,
                    steps: 0,
                    persisted: false,
                    available: false,
                },
                active: None,
                snapshot: None,
            })),
        }
    }

    fn snapshot(&self, generation: u32) -> Result<Arc<Snapshot>, Error> {
        self.session
            .lock()
            .map_err(|_| Error::Unavailable)?
            .snapshot(generation)
    }

    pub(crate) fn integrations(&self) -> Result<(bool, bool), Error> {
        let desktop = self.desktop.lock().map_err(|_| Error::Unavailable)?;
        Ok((
            desktop.setup.as_ref().is_some_and(Setup::associated),
            desktop.installation.is_some(),
        ))
    }

    fn sync(&self, desktop: &mut Desktop) -> Result<(), Error> {
        if !cfg!(feature = "synthetic-library") && desktop.setup.is_none() {
            let setup = Setup::native().inspect_err(|_| {
                self.diagnostics.record(Diagnostic::Setup {
                    code: SetupCode::Unavailable,
                });
            })?;
            self.diagnostics.record(Diagnostic::Setup {
                code: setup.diagnostic_code(),
            });
            desktop.setup = Some(setup);
        }
        let Some(setup) = &mut desktop.setup else {
            if desktop.installation.is_none() {
                desktop.installation = installation()?;
            }
            return Ok(());
        };
        setup.revalidate();
        if desktop.epoch == setup.view.epoch {
            return Ok(());
        }
        {
            let mut state = self.session.lock().map_err(|_| Error::Unavailable)?;
            state.active = None;
            state.snapshot = None;
            state.summary.scan += 1;
            state.summary.generation += 1;
            state.summary.available = false;
            state.summary.persisted = false;
            state.summary.steps = 0;
            state.summary.phase = Phase::Unconfigured;
        }
        desktop.installation = None;
        desktop.started = false;
        if let Some(content) = setup.content() {
            desktop.installation = Some(open(content, &setup.locations)?);
        }
        desktop.epoch = setup.view.epoch;
        Ok(())
    }

    pub(crate) fn setup_request(&self, body: &InvokeBody) -> Result<setup::Request, Error> {
        payload(body).inspect_err(|_| self.diagnostics.record(Diagnostic::Unknown))
    }

    fn configure(&self, request: setup::Request) -> Result<SetupCode, Error> {
        let mut desktop = self.desktop.lock().map_err(|_| Error::Unavailable)?;
        let setup = desktop.setup.as_mut().ok_or(Error::Unavailable)?;
        setup.apply(request)?;
        self.sync(&mut desktop)?;
        desktop
            .setup
            .as_ref()
            .map(Setup::diagnostic_code)
            .ok_or(Error::Unavailable)
    }

    fn start(&self, app: AppHandle, expected: Option<u32>) -> Result<Report, Error> {
        let mut desktop = self.desktop.lock().map_err(|_| Error::Unavailable)?;
        self.sync(&mut desktop)?;
        if let Some(scan) = expected {
            let state = self.session.lock().map_err(|_| Error::Unavailable)?;
            if state.summary.scan != scan {
                return Err(Error::Stale);
            }
            if state.active.is_some() {
                return Err(Error::Busy);
            }
            drop(state);
            if let Some(setup) = &mut desktop.setup {
                setup.refresh();
            }
            self.sync(&mut desktop)?;
        } else if let Some(setup) = &mut desktop.setup {
            setup.check_approval();
        }
        let mut state = self.session.lock().map_err(|_| Error::Unavailable)?;
        let setup = desktop.setup.as_ref().map(|setup| setup.view.clone());
        if let Some(installation) = &desktop.installation {
            if !desktop.started || expected.is_some() {
                let operation = if desktop.started {
                    installation.scanner.rescan()
                } else {
                    installation.scanner.startup()
                };
                state.active = Some(operation.id);
                state.summary.scan += 1;
                state.summary.steps = 0;
                state.summary.phase = Phase::Scanning;
                let diagnostics = self.diagnostics.clone();
                let session = self.session.clone();
                let content = installation.content.clone();
                let scan = state.summary.scan;
                tauri::async_runtime::spawn_blocking(move || {
                    monitor(app, operation, session, content, scan, diagnostics)
                });
                desktop.started = true;
            }
        }
        Ok(Report {
            summary: state.summary,
            setup,
        })
    }

    fn cancel(&self, scan: u32) -> Result<(), Error> {
        let desktop = self.desktop.lock().map_err(|_| Error::Unavailable)?;
        let installation = desktop.installation.as_ref().ok_or(Error::Unavailable)?;
        let state = self.session.lock().map_err(|_| Error::Unavailable)?;
        if state.summary.scan != scan {
            return Err(Error::Stale);
        }
        let active = state.active.ok_or(Error::Stale)?;
        installation
            .scanner
            .cancel(active)
            .then_some(())
            .ok_or(Error::Stale)
    }
}

pub(crate) fn scan_event(
    phase: Phase,
    index: Option<&ContentIndex>,
    persisted: bool,
) -> Diagnostic {
    let code = match phase {
        Phase::Cached => ScanCode::Cached,
        Phase::Ready => ScanCode::Ready,
        Phase::Cancelled => ScanCode::Cancelled,
        Phase::Failed => ScanCode::Failed,
        _ => return Diagnostic::Unknown,
    };
    Diagnostic::Scan {
        code,
        cars: index.map_or(0, |data| data.cars.len()),
        tracks: index.map_or(0, |data| data.tracks.len()),
        warnings: index.map_or(0, |data| data.warnings.len()),
        persisted,
    }
}

fn monitor(
    app: AppHandle,
    operation: scan::Operation,
    session: Arc<Mutex<Session>>,
    content: PathBuf,
    scan: u32,
    diagnostics: Diagnostics,
) {
    use scan::{Event, Outcome};
    use std::sync::mpsc::RecvTimeoutError;
    loop {
        let event = operation.events.recv_timeout(Duration::from_millis(100));
        let (phase, index, persisted) = match event {
            Ok(Event::Cached { id, index, .. }) if id == operation.id => {
                (Phase::Cached, Some(index), false)
            }
            Ok(Event::Finished { id, outcome, .. }) if id == operation.id => match outcome {
                Outcome::Completed {
                    index, persisted, ..
                } => (Phase::Ready, Some(index), persisted),
                Outcome::Cancelled | Outcome::Superseded => (Phase::Cancelled, None, false),
                Outcome::Failed(_) => (Phase::Failed, None, false),
            },
            Ok(_) => continue,
            Err(RecvTimeoutError::Disconnected) => (Phase::Failed, None, false),
            Err(RecvTimeoutError::Timeout) => {
                if let Ok(progress) = operation.progress.try_recv() {
                    let Ok(mut state) = session.lock() else {
                        return;
                    };
                    if !state.accepts(scan, progress.id) {
                        return;
                    }
                    state.summary.steps = progress.steps;
                    drop(state);
                    let _ = app.emit_to("main", "library-changed", LIBRARY_CHANGED);
                }
                continue;
            }
        };
        let diagnostic = scan_event(phase, index.as_deref(), persisted);
        let snapshot = index.map(|index| Snapshot {
            previews: preview::Previews::new(&content, index.clone()).ok(),
            index,
        });
        let Ok(mut state) = session.lock() else {
            return;
        };
        if !state.accepts(scan, operation.id) {
            return;
        }
        state.update(operation.id, phase, snapshot);
        state.summary.persisted = persisted;
        drop(state);
        diagnostics.record(diagnostic);
        let _ = app.emit_to("main", "library-changed", LIBRARY_CHANGED);
        if phase != Phase::Cached {
            return;
        }
    }
}

#[tauri::command]
pub(crate) async fn get_library(
    request: Request<'_>,
    app: AppHandle,
    library: State<'_, Library>,
) -> Result<Report, Error> {
    payload::<super::StatusRequest>(request.body())?;
    let service = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.start(app, None))
        .await
        .map_err(|_| Error::Unavailable)?
}

#[tauri::command]
pub(crate) async fn update_setup(
    request: Request<'_>,
    library: State<'_, Library>,
) -> Result<(), Error> {
    let input = library.setup_request(request.body())?;
    let service = library.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || service.configure(input))
        .await
        .unwrap_or(Err(Error::Unavailable));
    library.diagnostics.setup_result(result)
}

#[tauri::command]
pub(crate) async fn refresh_library(
    request: Request<'_>,
    app: AppHandle,
    library: State<'_, Library>,
) -> Result<Report, Error> {
    let input = payload::<ScanRequest>(request.body())?;
    let service = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.start(app, Some(input.scan)))
        .await
        .map_err(|_| Error::Unavailable)?
}

#[tauri::command]
pub(crate) async fn cancel_scan(
    request: Request<'_>,
    library: State<'_, Library>,
) -> Result<(), Error> {
    let input = payload::<ScanRequest>(request.body())?;
    let service = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.cancel(input.scan))
        .await
        .map_err(|_| Error::Unavailable)?
}

#[tauri::command]
pub(crate) async fn get_index(
    request: Request<'_>,
    library: State<'_, Library>,
) -> Result<serde_json::Value, Error> {
    let input = payload::<IndexRequest>(request.body())?;
    let snapshot = library.snapshot(input.generation)?;
    let index =
        tauri::async_runtime::spawn_blocking(move || serde_json::to_value(&*snapshot.index))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)?;
    library.snapshot(input.generation)?;
    Ok(index)
}

#[tauri::command]
pub(crate) async fn get_preview(
    request: Request<'_>,
    library: State<'_, Library>,
) -> Result<Response, Error> {
    let input = payload::<PreviewRequest>(request.body())?;
    let generation = input.generation;
    let snapshot = library.snapshot(generation)?;
    let item = input
        .item
        .resolve(&snapshot.index)
        .ok_or(Error::InvalidRequest)?;
    let previews = snapshot.previews.as_ref().ok_or(Error::Invalid)?;
    let receiver = previews.request(&item);
    let outcome = tauri::async_runtime::spawn_blocking(move || receiver.recv())
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(|_| Error::Unavailable)?;
    library.snapshot(generation)?;
    match outcome {
        preview::Outcome::Thumbnail(bytes) => Ok(Response::new(bytes.to_vec())),
        preview::Outcome::Busy => Err(Error::Busy),
        preview::Outcome::Missing => Err(Error::Missing),
        preview::Outcome::Invalid => Err(Error::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cm_domain::content::{Car, CarId, Skin, SkinId};
    use serde_json::json;
    use std::fs;

    #[test]
    fn library_changed_serializes_only_the_version() {
        assert_eq!(json!(LIBRARY_CHANGED), json!({ "version": 1 }));
    }

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn next_event(operation: &scan::Operation) -> scan::Event {
        operation
            .events
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
    }

    fn persisted_index(operation: &scan::Operation) -> Arc<ContentIndex> {
        match next_event(operation) {
            scan::Event::Finished {
                id,
                outcome:
                    scan::Outcome::Completed {
                        index, persisted, ..
                    },
                ..
            } => {
                assert_eq!(id, operation.id);
                assert!(persisted);
                index
            }
            event => panic!("expected completed scan, got {event:?}"),
        }
    }

    #[test]
    fn synthetic_startup_emits_cached_index_before_revalidation() {
        let root = std::env::temp_dir().join(format!("cm-library-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let fixture = Fixture(root.canonicalize().unwrap());
        let cars = fixture.0.join("content/cars");
        fs::create_dir_all(cars.join("original")).unwrap();
        fs::create_dir_all(fixture.0.join("content/tracks/circuit")).unwrap();

        let cold = synthetic_installation(&fixture.0).unwrap();
        let original = persisted_index(&cold.scanner.startup());
        assert_eq!(original.cars.len(), 1);
        assert_eq!(original.cars[0].id.0, "original");
        assert_eq!(original.tracks.len(), 1);
        assert_eq!(original.tracks[0].id.0, "circuit");
        drop(cold);

        fs::rename(cars.join("original"), cars.join("replacement")).unwrap();
        let warm = synthetic_installation(&fixture.0).unwrap();
        let operation = warm.scanner.startup();
        match next_event(&operation) {
            scan::Event::Cached { id, index, .. } => {
                assert_eq!(id, operation.id);
                assert_eq!(index, original);
            }
            event => panic!("expected cached index, got {event:?}"),
        }
        let refreshed = persisted_index(&operation);
        assert_eq!(refreshed.cars.len(), 1);
        assert_eq!(refreshed.cars[0].id.0, "replacement");
        assert_eq!(refreshed.tracks, original.tracks);
        assert_eq!(warm.scanner.completed().unwrap(), refreshed);
    }

    fn snapshot() -> Snapshot {
        let id = CarId("car".into());
        let skin = Skin {
            id: SkinId {
                car: id.clone(),
                folder: "skin".into(),
            },
            name: "Blue".into(),
            warnings: vec![],
        };
        let car = Car {
            id,
            name: "GT".into(),
            skins: vec![skin],
            warnings: vec![],
        };
        Snapshot {
            index: Arc::new(ContentIndex {
                cars: vec![car],
                tracks: vec![],
                warnings: vec![],
            }),
            previews: None,
        }
    }

    #[test]
    fn commands_only_accept_versioned_objects_and_index_coordinates() {
        for body in [
            InvokeBody::Raw(vec![]),
            InvokeBody::Json(json!([1, 2])),
            InvokeBody::Json(json!({"version": 2, "scan": 1})),
            InvokeBody::Json(json!({"version": 1, "scan": 1, "path": "/box"})),
        ] {
            assert!(payload::<ScanRequest>(&body).is_err());
        }
        let mut input =
            json!({"version": 1, "generation": 3, "item": {"kind": "skin", "row": 0, "child": 0}});
        let request = payload::<PreviewRequest>(&InvokeBody::Json(input.clone())).unwrap();
        let data = snapshot();
        assert_eq!(
            request.item.resolve(&data.index),
            Some(preview::Item::Skin(data.index.cars[0].skins[0].id.clone()))
        );
        assert!(Item::Skin { row: 0, child: 1 }
            .resolve(&data.index)
            .is_none());
        input["item"]["path"] = json!("preview.png");
        assert!(payload::<PreviewRequest>(&InvokeBody::Json(input)).is_err());
        let extra = InvokeBody::Json(json!({"version": 1, "generation": 1, "root": "/box"}));
        assert!(payload::<IndexRequest>(&extra).is_err());
        assert!(payload::<super::super::StatusRequest>(&extra).is_err());
    }

    #[test]
    fn setup_only_accepts_versioned_actions_and_manual_paths() {
        let request = |action| {
            InvokeBody::Json(json!({
                "version": 1, "revision": "review", "action": action
            }))
        };
        for action in [
            json!({"kind":"select","index":-1}),
            json!({"kind":"library","path":"/tmp"}),
            json!({"kind":"inspect","path":"/tmp"}),
            json!({"kind":"confirm","destination":"/tmp"}),
            json!({"kind":"discover","roots":[]}),
            json!({"kind":"manual","path":true}),
        ] {
            assert!(payload::<setup::Request>(&request(action)).is_err());
        }
        let invalid = InvokeBody::Json(json!({
            "version": 2, "revision": "review", "action": {"kind":"discover"}
        }));
        assert!(payload::<setup::Request>(&invalid).is_err());
        assert!(payload::<setup::Request>(&request(json!({"kind":"discover"}))).is_ok());
    }

    #[test]
    fn switching_scanners_rejects_overlapping_operations_and_old_snapshots() {
        let root = std::env::temp_dir().join(format!("cm-switch-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let fixture = Fixture(root.canonicalize().unwrap());
        for name in ["first", "second"] {
            let content = fixture.0.join(name).join("content");
            fs::create_dir_all(content.join("cars/shared")).unwrap();
            fs::create_dir_all(content.join("tracks/shared")).unwrap();
        }
        let library = Library::new();
        let locations = Locations {
            config: fixture.0.join("config/content-manager-linux"),
            data: fixture.0.join("data/content-manager-linux"),
            cache: fixture.0.join("cache/content-manager-linux"),
            state: fixture.0.join("state/content-manager-linux"),
        };
        library.desktop.lock().unwrap().setup = Some(Setup::start(locations, Vec::new()));
        let select = |name: &str| {
            let game = fixture.0.join(name);
            fs::write(game.join("acs.exe"), b"synthetic").unwrap();
            let input = {
                let desktop = library.desktop.lock().unwrap();
                let setup = desktop.setup.as_ref().unwrap();
                InvokeBody::Json(json!({
                    "version": 1, "revision": setup.view.revision,
                    "action": {"kind": "manual", "path": game}
                }))
            };
            library.configure(payload(&input).unwrap()).unwrap();
        };
        select("first");
        let startup = || {
            let desktop = library.desktop.lock().unwrap();
            desktop.installation.as_ref().unwrap().scanner.startup()
        };
        let old = startup();
        let first = persisted_index(&old);
        let (scan, generation) = {
            let mut session = library.session.lock().unwrap();
            session.active = Some(old.id);
            session.update(old.id, Phase::Ready, Some(snapshot()));
            (session.summary.scan, session.summary.generation)
        };
        select("second");
        assert!(matches!(library.snapshot(generation), Err(Error::Stale)));
        let current = startup();
        assert_eq!(first.cars, persisted_index(&current).cars);
        {
            let mut session = library.session.lock().unwrap();
            assert!(!session.summary.available);
            session.active = Some(current.id);
            assert!(!session.accepts(scan, old.id));
            assert!(!session.accepts(scan, current.id));
            assert!(session.accepts(session.summary.scan, current.id));
        }
        let desktop = library.desktop.lock().unwrap();
        let second = desktop.installation.as_ref().unwrap();
        fs::create_dir(second.content.join("cars/added")).unwrap();
        assert_eq!(persisted_index(&second.scanner.rescan()).cars.len(), 2);
    }

    #[test]
    fn cancelled_cache_and_late_operations_cannot_replace_completed_content() {
        let locations = Locations {
            config: PathBuf::new(),
            data: PathBuf::new(),
            cache: PathBuf::new(),
            state: PathBuf::new(),
        };
        let installation = open(PathBuf::new(), &locations).unwrap();
        let old = installation.scanner.startup().id;
        let current = installation.scanner.rescan().id;
        let library = Library::new();
        let mut session = library.session.lock().unwrap();
        session.active = Some(old);
        session.update(old, Phase::Cached, Some(snapshot()));
        assert!(session.snapshot(1).is_ok());
        session.update(old, Phase::Cancelled, None);
        assert!(!session.summary.available);
        assert!(matches!(session.snapshot(1), Err(Error::Stale)));
        session.active = Some(current);
        session.update(old, Phase::Ready, Some(snapshot()));
        assert!(!session.summary.available);
        session.update(current, Phase::Ready, Some(snapshot()));
        assert!(session.snapshot(3).is_ok());
        session.update(old, Phase::Cached, Some(snapshot()));
        assert_eq!(session.summary.phase, Phase::Ready);
        assert_eq!(session.summary.generation, 3);
    }

    #[cfg(not(feature = "synthetic-library"))]
    #[test]
    fn startup_has_no_implicit_installation() {
        let library = Library::new();
        assert!(library.desktop.lock().unwrap().installation.is_none());
        assert!(!library.session.lock().unwrap().summary.available);
    }
}
