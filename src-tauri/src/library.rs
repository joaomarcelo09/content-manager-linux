use cm_adapters::ac::{preview, scan};
use cm_domain::content::ContentIndex;
#[cfg(any(test, feature = "synthetic-library"))]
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

fn payload<T: DeserializeOwned>(body: &InvokeBody) -> Result<T, Error> {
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
enum Phase {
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

#[cfg(any(test, feature = "synthetic-library"))]
fn open(content: PathBuf, locations: &Locations) -> Result<Installation, Error> {
    let scanner = scan::Scanner::new(content.clone(), locations).map_err(|_| Error::Unavailable)?;
    Ok(Installation { content, scanner })
}

pub(crate) struct Library {
    installation: Result<Option<Installation>, Error>,
    session: Arc<Mutex<Session>>,
}

impl Library {
    pub(crate) fn new() -> Self {
        Self {
            installation: installation(),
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

    fn configured(&self) -> Result<Option<&Installation>, Error> {
        self.installation
            .as_ref()
            .map(Option::as_ref)
            .map_err(|_| Error::Unavailable)
    }

    fn start(&self, app: AppHandle, expected: Option<u32>) -> Result<Summary, Error> {
        let mut state = self.session.lock().map_err(|_| Error::Unavailable)?;
        let Some(installation) = self.configured()? else {
            return expected.map_or(Ok(state.summary), |_| Err(Error::Unavailable));
        };
        let operation = match expected {
            None if state.summary.scan != 0 => return Ok(state.summary),
            None => installation.scanner.startup(),
            Some(scan) if scan != state.summary.scan => return Err(Error::Stale),
            Some(_) if state.active.is_some() => return Err(Error::Busy),
            Some(_) => installation.scanner.rescan(),
        };
        state.active = Some(operation.id);
        state.summary.scan += 1;
        state.summary.steps = 0;
        state.summary.phase = Phase::Scanning;
        let session = self.session.clone();
        let content = installation.content.clone();
        tauri::async_runtime::spawn_blocking(move || monitor(app, operation, session, content));
        Ok(state.summary)
    }
}

fn monitor(
    app: AppHandle,
    operation: scan::Operation,
    session: Arc<Mutex<Session>>,
    content: PathBuf,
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
                    if state.active != Some(progress.id) {
                        return;
                    }
                    state.summary.steps = progress.steps;
                    drop(state);
                    let _ = app.emit_to("main", "library-changed", LIBRARY_CHANGED);
                }
                continue;
            }
        };
        let snapshot = index.map(|index| Snapshot {
            previews: preview::Previews::new(&content, index.clone()).ok(),
            index,
        });
        let Ok(mut state) = session.lock() else {
            return;
        };
        if state.active != Some(operation.id) {
            return;
        }
        state.update(operation.id, phase, snapshot);
        state.summary.persisted = persisted;
        drop(state);
        let _ = app.emit_to("main", "library-changed", LIBRARY_CHANGED);
        if phase != Phase::Cached {
            return;
        }
    }
}

#[tauri::command]
pub(crate) fn get_library(
    request: Request<'_>,
    app: AppHandle,
    library: State<'_, Library>,
) -> Result<Summary, Error> {
    payload::<super::StatusRequest>(request.body())?;
    library.start(app, None)
}

#[tauri::command]
pub(crate) fn refresh_library(
    request: Request<'_>,
    app: AppHandle,
    library: State<'_, Library>,
) -> Result<Summary, Error> {
    let input = payload::<ScanRequest>(request.body())?;
    library.start(app, Some(input.scan))
}

#[tauri::command]
pub(crate) fn cancel_scan(request: Request<'_>, library: State<'_, Library>) -> Result<(), Error> {
    let input = payload::<ScanRequest>(request.body())?;
    let installation = library.configured()?.ok_or(Error::Unavailable)?;
    let state = library.session.lock().map_err(|_| Error::Unavailable)?;
    if state.summary.scan != input.scan {
        return Err(Error::Stale);
    }
    let active = state.active.ok_or(Error::Stale)?;
    installation
        .scanner
        .cancel(active)
        .then_some(())
        .ok_or(Error::Stale)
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
        assert!(library.configured().unwrap().is_none());
        assert!(!library.session.lock().unwrap().summary.available);
    }
}
