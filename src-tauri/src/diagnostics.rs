use crate::library::{payload, Error, Library};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tauri::ipc::Request;
use tauri::{State, WebviewWindow};

mod save;

const MAX_EVENTS: usize = 32_768;
const RETENTION: usize = 2 * 1024 * 1024;
const EXPORT: usize = 1024 * 1024;
const COMPLETE: &str = "{\"version\":1,\"truncated\":false,\"events\":[\n";
const TRUNCATED: &str = "{\"version\":1,\"truncated\":true,\"events\":[\n";
const SEPARATOR: &str = ",\n";
const END: &str = "\n]}";

#[derive(Serialize)]
#[serde(tag = "category", rename_all = "camelCase")]
pub(crate) enum Event {
    Status {
        code: StatusCode,
    },
    Setup {
        code: SetupCode,
    },
    Scan {
        code: ScanCode,
        cars: usize,
        tracks: usize,
        warnings: usize,
        persisted: bool,
    },
    Unknown,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum StatusCode {
    Available,
    LocationsUnavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SetupCode {
    Unconfigured,
    Selected,
    Confirmed,
    NeedsAttention,
    Unavailable,
    Stale,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ScanCode {
    Cached,
    Ready,
    Cancelled,
    Failed,
}

#[derive(Default, Clone)]
struct History {
    events: VecDeque<Arc<str>>,
    bytes: usize,
    truncated: bool,
}

impl History {
    fn size(&self) -> usize {
        let header = if self.truncated { TRUNCATED } else { COMPLETE };
        header.len()
            + self.bytes
            + self.events.len().saturating_sub(1) * SEPARATOR.len()
            + END.len()
    }

    fn trim(&mut self, limit: usize) {
        while self.events.len() > MAX_EVENTS || self.size() > limit {
            let Some(event) = self.events.pop_front() else {
                break;
            };
            self.bytes -= event.len();
            self.truncated = true;
        }
    }

    fn report(mut self) -> String {
        self.trim(EXPORT);
        let mut json = String::with_capacity(self.size());
        json.push_str(if self.truncated { TRUNCATED } else { COMPLETE });
        for (index, event) in self.events.iter().enumerate() {
            if index > 0 {
                json.push_str(SEPARATOR);
            }
            json.push_str(event);
        }
        json.push_str(END);
        json
    }
}

#[derive(Default, Clone)]
pub(crate) struct Diagnostics {
    history: Arc<Mutex<History>>,
    preview: Arc<Mutex<Option<Preview>>>,
    saving: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Clone, Serialize)]
pub(crate) struct Preview {
    version: u8,
    revision: u32,
    report: Arc<str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRequest {
    #[serde(rename = "version")]
    _version: u8,
    revision: u32,
}

impl Diagnostics {
    pub(crate) fn record(&self, event: Event) {
        let Ok(json) = serde_json::to_string(&event) else {
            return;
        };
        if let Ok(mut history) = self.history.try_lock() {
            history.bytes += json.len();
            history.events.push_back(json.into());
            history.trim(RETENTION);
        }
    }

    pub(crate) fn setup_result(&self, result: Result<SetupCode, Error>) -> Result<(), Error> {
        match result {
            Ok(code) => {
                self.record(Event::Setup { code });
                Ok(())
            }
            Err(error) => {
                let code = match error {
                    Error::Stale => SetupCode::Stale,
                    Error::Unavailable => SetupCode::Unavailable,
                    _ => SetupCode::NeedsAttention,
                };
                self.record(Event::Setup { code });
                Err(error)
            }
        }
    }

    fn snapshot(&self) -> Result<Preview, Error> {
        let mut current = self.preview.lock().map_err(|_| Error::Unavailable)?;
        let history = self.history.lock().map_err(|_| Error::Unavailable)?.clone();
        let revision = current
            .as_ref()
            .map_or(1, |last| last.revision.wrapping_add(1));
        let preview = Preview {
            version: 1,
            revision,
            report: history.report().into(),
        };
        *current = Some(preview.clone());
        Ok(preview)
    }

    fn report(&self, revision: u32) -> Result<Arc<str>, Error> {
        self.preview
            .lock()
            .map_err(|_| Error::Unavailable)?
            .as_ref()
            .filter(|preview| preview.revision == revision)
            .map(|preview| preview.report.clone())
            .ok_or(Error::Stale)
    }
}

#[tauri::command]
pub(crate) async fn preview_diagnostics(
    request: Request<'_>,
    library: State<'_, Library>,
) -> Result<Preview, Error> {
    payload::<crate::StatusRequest>(request.body())?;
    let diagnostics = library.diagnostics.clone();
    tauri::async_runtime::spawn_blocking(move || diagnostics.snapshot())
        .await
        .map_err(|_| Error::Unavailable)?
}

#[tauri::command]
pub(crate) async fn export_diagnostics(
    request: Request<'_>,
    window: WebviewWindow,
    library: State<'_, Library>,
) -> Result<save::Outcome, Error> {
    let input = payload::<ExportRequest>(request.body())?;
    let diagnostics = &library.diagnostics;
    let _guard = save::Guard::begin(diagnostics.saving.clone())?;
    let report = diagnostics.report(input.revision)?;
    let destination = save::choose(window).await?;
    tauri::async_runtime::spawn_blocking(move || save::write(destination, &report))
        .await
        .map_err(|_| Error::Unavailable)?
}

#[cfg(test)]
mod tests;
