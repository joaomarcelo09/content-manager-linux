use crate::library::Error;
use futures_channel::oneshot;
use gtk::prelude::*;
use gtk::{FileChooserAction, FileChooserDialog, ResponseType};
use serde::Serialize;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::WebviewWindow;

pub(super) struct Guard(Arc<AtomicBool>);

impl Guard {
    pub(super) fn begin(saving: Arc<AtomicBool>) -> Result<Self, Error> {
        if saving.swap(true, Ordering::AcqRel) {
            return Err(Error::Busy);
        }
        Ok(Self(saving))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Outcome {
    Cancelled,
    Saved,
}

pub(super) async fn choose(window: WebviewWindow) -> Result<Option<PathBuf>, Error> {
    let (send, receive) = oneshot::channel();
    let owner = window.clone();
    window
        .run_on_main_thread(move || {
            let Ok(parent) = owner.gtk_window() else {
                return;
            };
            let dialog = FileChooserDialog::builder()
                .title("Export diagnostics to a new local file")
                .transient_for(&parent)
                .modal(true)
                .action(FileChooserAction::Save)
                .build();
            dialog.set_local_only(true);
            dialog.set_create_folders(false);
            dialog.set_current_name("diagnostics.json");
            dialog.add_button("Cancel", ResponseType::Cancel);
            dialog.add_button("Save", ResponseType::Accept);
            dialog.set_default_response(ResponseType::Accept);
            let sender = RefCell::new(Some(send));
            dialog.connect_response(move |dialog, response| {
                let Some(sender) = sender.take() else {
                    return;
                };
                let result = match response {
                    ResponseType::Accept => dialog.filename().map(Some).ok_or(Error::Unavailable),
                    _ => Ok(None),
                };
                dialog.close();
                let _ = sender.send(result);
            });
            dialog.show();
        })
        .map_err(|_| Error::Unavailable)?;
    receive.await.map_err(|_| Error::Unavailable)?
}

pub(super) fn write(destination: Option<PathBuf>, report: &str) -> Result<Outcome, Error> {
    let Some(path) = destination else {
        return Ok(Outcome::Cancelled);
    };
    cm_adapters::linux::diagnostics::save(&path, report.as_bytes())
        .map_err(|_| Error::Unavailable)?;
    Ok(Outcome::Saved)
}
