// Only the native window can register a file. IPC receives short-lived handles, never a path argument.
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{DragDropEvent, Emitter, WindowEvent};
struct DropFile {
    handle: String,
    path: PathBuf,
    at: Instant,
}
static FILES: Mutex<VecDeque<DropFile>> = Mutex::new(VecDeque::new());
const EXPIRED: &str = "Drop the archive again. This review has expired.";
const LIMIT: usize = 16;

pub(crate) fn register(paths: &[PathBuf]) -> Vec<(String, String)> {
    let mut result = vec![];
    let Ok(mut files) = FILES.lock() else {
        return result;
    };
    if paths.len() > LIMIT {
        return result;
    }
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !path.is_absolute()
            || name.starts_with('.')
            || name.chars().any(char::is_control)
            || !matches!(
                path.extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("zip" | "7z")
            )
        {
            continue;
        }
        let handle = format!("drop/{:032x}", rand_id());
        files.push_back(DropFile {
            handle: handle.clone(),
            path: path.clone(),
            at: Instant::now(),
        });
        result.push((handle, name.to_string()));
    }
    while files.len() > LIMIT {
        files.pop_front();
    }
    result
}
fn rand_id() -> u128 {
    use std::hash::{BuildHasher, RandomState};
    let id = || RandomState::new().hash_one(0u8) as u128;
    (id() << 64) | id()
}
pub(crate) fn resolve(handle: &str) -> Result<PathBuf, String> {
    let mut files = FILES.lock().map_err(|_| EXPIRED)?;
    files.retain(|f| f.at.elapsed() < Duration::from_secs(1800));
    files
        .iter()
        .find(|f| f.handle == handle)
        .map(|f| f.path.clone())
        .ok_or_else(|| EXPIRED.into())
}
pub(crate) fn event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    if let WindowEvent::DragDrop(event) = event {
        match event {
            DragDropEvent::Enter { .. } => {
                let _ = window.emit("mod-hover", true);
            }
            DragDropEvent::Leave => {
                let _ = window.emit("mod-hover", false);
            }
            DragDropEvent::Drop { paths, .. } => {
                let files = register(paths);
                let _ = window.emit("mod-drop", (paths.len(), files));
            }
            _ => {}
        }
    }
}
#[test]
fn only_native_archive_handles_resolve() {
    let paths = [
        "/tmp/car.ZIP",
        "/tmp/track.7z",
        "/tmp/script.exe",
        "relative.zip",
    ]
    .map(PathBuf::from);
    let files = register(&paths);
    assert_eq!(files.len(), 2);
    assert_eq!(resolve(&files[0].0).unwrap(), paths[0]);
    assert!(resolve("drop/../../other.zip").is_err());
    assert!(resolve("/tmp/car.ZIP").is_err());
}
