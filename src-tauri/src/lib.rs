mod diagnostics;
mod drops;
mod library;
mod setup;

use cm_adapters::{ac, linux::Xdg, steam};
use cm_domain::{status, Integration, LocationProvider};
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusRequest {
    version: u8,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum IntegrationState {
    NotConfigured,
    Selected,
}

impl From<Integration> for IntegrationState {
    fn from(value: Integration) -> Self {
        match value {
            Integration::NotConfigured => Self::NotConfigured,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusResponse {
    app_version: &'static str,
    steam: IntegrationState,
    game: IntegrationState,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
enum StatusError {
    InvalidRequest,
    LocationsUnavailable,
}

fn read_status(
    body: &InvokeBody,
    locations: &impl LocationProvider,
) -> Result<StatusResponse, StatusError> {
    let InvokeBody::Json(value) = body else {
        return Err(StatusError::InvalidRequest);
    };
    if !value.is_object() {
        return Err(StatusError::InvalidRequest);
    }
    let request = StatusRequest::deserialize(value).map_err(|_| StatusError::InvalidRequest)?;
    if request.version != 1 {
        return Err(StatusError::InvalidRequest);
    }
    let state = status(locations, &steam::Unconfigured, &ac::Unconfigured)
        .map_err(|_| StatusError::LocationsUnavailable)?;
    Ok(StatusResponse {
        app_version: env!("CARGO_PKG_VERSION"),
        steam: state.steam.into(),
        game: state.game.into(),
    })
}

#[tauri::command]
async fn get_status(
    request: Request<'_>,
    library: tauri::State<'_, library::Library>,
) -> Result<StatusResponse, StatusError> {
    use diagnostics::{Event, StatusCode};
    let result = status_for(request.body(), library.inner()).await;
    let event = match &result {
        Ok(_) => Event::Status {
            code: StatusCode::Available,
        },
        Err(StatusError::LocationsUnavailable) => Event::Status {
            code: StatusCode::LocationsUnavailable,
        },
        Err(StatusError::InvalidRequest) => Event::Unknown,
    };
    library.diagnostics.record(event);
    result
}

async fn status_for(
    body: &InvokeBody,
    library: &library::Library,
) -> Result<StatusResponse, StatusError> {
    let mut status = read_status(body, &Xdg)?;
    let service = library.clone();
    let (steam, game) = tauri::async_runtime::spawn_blocking(move || service.integrations())
        .await
        .map_err(|_| StatusError::LocationsUnavailable)?
        .map_err(|_| StatusError::LocationsUnavailable)?;
    if steam {
        status.steam = IntegrationState::Selected;
    }
    if game {
        status.game = IntegrationState::Selected;
    }
    Ok(status)
}

pub fn run() {
    tauri::Builder::default()
        .on_window_event(drops::event)
        .manage(library::Library::new())
        .invoke_handler(tauri::generate_handler![
            get_status,
            library::drive::practice,
            library::get_library,
            library::update_setup,
            library::get_index,
            library::refresh_library,
            library::cancel_scan,
            diagnostics::preview_diagnostics,
            diagnostics::export_diagnostics,
            library::get_preview
        ])
        .run(tauri::generate_context!())
        .expect("could not start Content Manager Linux");
}

#[cfg(test)]
mod tests {
    use super::*;
    use cm_domain::{Locations, MissingHome};
    use serde_json::{json, to_value};

    struct Sandbox(bool);

    impl LocationProvider for Sandbox {
        fn locations(&self) -> Result<Locations, MissingHome> {
            if !self.0 {
                return Err(MissingHome);
            }
            Ok(Locations {
                config: "/box/config".into(),
                data: "/box/data".into(),
                cache: "/box/cache".into(),
                state: "/box/state".into(),
            })
        }
    }

    #[test]
    fn serializes_status_and_failure_without_paths() {
        let body = InvokeBody::Json(json!({"version": 1}));
        let result = read_status(&body, &Sandbox(true)).unwrap();
        assert_eq!(
            to_value(result).unwrap(),
            json!({
                "appVersion": env!("CARGO_PKG_VERSION"),
                "steam": "notConfigured",
                "game": "notConfigured"
            })
        );
        let error = read_status(&body, &Sandbox(false)).unwrap_err();
        let expected = json!({"code": "locationsUnavailable"});
        assert_eq!(to_value(error).unwrap(), expected);
    }

    #[test]
    fn rejects_malformed_or_extended_payloads_before_resolution() {
        for body in [
            InvokeBody::Raw(vec![]),
            InvokeBody::Json(json!(null)),
            InvokeBody::Json(json!([1])),
            InvokeBody::Json(json!({})),
            InvokeBody::Json(json!({"version": "1"})),
            InvokeBody::Json(json!({"version": 2})),
            InvokeBody::Json(json!({"version": 1, "path": "/box"})),
        ] {
            let error = read_status(&body, &Sandbox(false)).unwrap_err();
            assert_eq!(to_value(error).unwrap(), json!({"code": "invalidRequest"}));
        }
    }

    #[test]
    fn only_local_main_window_can_request_status() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        assert_eq!(capability["local"], true);
        assert!(capability.get("remote").is_none());
        assert!(capability.get("webviews").is_none());
        assert_eq!(capability["windows"], json!(["main"]));
        assert_eq!(
            capability["permissions"],
            json!([
                "allow-get-status",
                "allow-practice",
                "allow-get-library",
                "allow-update-setup",
                "allow-get-index",
                "allow-refresh-library",
                "allow-cancel-scan",
                "allow-get-preview",
                "allow-preview-diagnostics",
                "allow-export-diagnostics",
                "core:event:allow-listen",
                "core:event:allow-unlisten",
            ])
        );
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let security = &config["app"]["security"];
        assert_eq!(security["capabilities"], json!(["main"]));
        let csp = security["csp"].as_str().unwrap();
        assert!(csp.contains("default-src 'none'"));
        assert!(!csp.contains("https:"));
        assert!(!csp.contains("unsafe"));
    }
}
