mod mods;
mod online;
mod settings;
mod store;
use super::{Library, Phase};
use cm_domain::practice::Selection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use store::{direct, ensure, Record, Result, Store, BUSY};
const SETUP: &str =
    "Drive requires the verified native Steam installation, AppID 244210, CachyOS v3 and Runtime 4.";
const SERVICE: &str =
    "Open Assetto Corsa from Steam with the launcher service enabled. Leave the official launcher idle.";
const STALE: &str = "The selection or configuration changed. Refresh the library and review again.";

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Action {
    Invitation,
    ToggleFullscreen,
    StartLauncher,
    PrepareJoin,
    LauncherReady {
        since: u64,
    },
    Server {
        generation: u32,
        link: String,
    },
    Join {
        generation: u32,
        join: online::Join,
    },
    Mods {
        request: mods::Operation,
    },
    Open {
        page: String,
    },
    Settings {
        group: settings::Group,
        request: settings::Operation,
    },
    Status,
    Preview {
        generation: u32,
        selection: Selection,
        #[serde(default, rename = "withoutCsp")]
        without_csp: bool,
    },
    Start {
        generation: u32,
        selection: Selection,
        #[serde(default, rename = "withoutCsp")]
        without_csp: bool,
        token: String,
    },
    Restore {
        key: String,
    },
    RecoverOnline {
        token: String,
    },
    Keep {
        key: String,
    },
}

struct Route {
    overrides: std::sync::OnceLock<String>,
    steam: PathBuf,
    game: PathBuf,
    client: PathBuf,
    proton: PathBuf,
}
impl Route {
    fn new() -> Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").ok_or(SETUP)?);
        let steam = home.join(".local/share/Steam");
        Ok(Self {
            overrides: Default::default(),
            game: steam.join("steamapps/common/assettocorsa"),
            client: steam.join("steamapps/common/SteamLinuxRuntime_4/pressure-vessel/bin/steam-runtime-launch-client"),
            proton: steam.join("compatibilitytools.d/Proton-CachyOS Latest-x86_64_v3/proton"),
            steam,
        })
    }
    fn command(&self) -> Command {
        let mut c = Command::new(&self.client);
        c.arg("--inside-app=244210")
            .arg(format!("--directory={}", self.game.display()))
            .arg("--")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        c
    }
    fn ready(&self, s: &Selection) -> Result<()> {
        let content = self.game.join("content");
        let mut ui = content.join("tracks").join(&s.track).join("ui");
        if s.layout != "Default" && !s.layout.is_empty() {
            ui.push(&s.layout);
        }
        for path in [
            &self.game.join("acs.exe"),
            &self.client,
            &self.proton,
            &content
                .join("cars")
                .join(&s.car)
                .join("skins")
                .join(&s.skin),
            &ui.join("ui_track.json"),
            &content.join("weather").join(&s.weather).join("weather.ini"),
        ] {
            direct(path)?;
            ensure(
                if path.ends_with(&s.skin) {
                    path.is_dir()
                } else {
                    path.is_file()
                },
                STALE,
            )?;
        }
        let mut launcher = false;
        for (pid, name) in processes()? {
            if name == "assettocorsa.ex" || name == "assettocorsa.exe" {
                let env = fs::read(pid.join("environ")).map_err(|_| SERVICE)?;
                let has = |v: &str| env.split(|b| *b == 0).any(|x| x == v.as_bytes());
                ensure(
                    has("SteamAppId=244210")
                        && env.split(|b| *b == 0).any(|x| {
                            x.starts_with(
                                format!(
                                    "STEAM_COMPAT_TOOL_PATHS={}:",
                                    self.proton.parent().unwrap().display()
                                )
                                .as_bytes(),
                            )
                        }),
                    SETUP,
                )?;
                launcher = true;
            }
        }
        ensure(launcher, SERVICE)?;
        let mut probe = self.command();
        probe
            .args([
                "/usr/bin/printenv",
                "SteamAppId",
                "STEAM_COMPAT_DATA_PATH",
                "STEAM_COMPAT_CLIENT_INSTALL_PATH",
                "WINEDLLOVERRIDES",
            ])
            .stdout(Stdio::piped());
        let mut child = probe.spawn().map_err(|_| SERVICE)?;
        let start = Instant::now();
        while child.try_wait().map_err(|_| SERVICE)?.is_none() {
            if start.elapsed() >= Duration::from_secs(5) {
                thread::spawn(move || {
                    let _ = child.wait_with_output();
                });
                return Err(
                    "Steam service did not respond. Check the launcher before retrying.".into(),
                );
            }
            thread::sleep(Duration::from_millis(50));
        }
        let reply = child.wait_with_output().map_err(|_| SERVICE)?;
        let expected = format!(
            "244210\n{}/steamapps/compatdata/244210\n{}\n",
            self.steam.display(),
            self.steam.display()
        );
        let tail = reply
            .stdout
            .strip_prefix(expected.as_bytes())
            .ok_or(SERVICE)?;
        let inherited = if reply.status.code() == Some(1) && tail.is_empty() {
            ""
        } else {
            ensure(reply.status.success(), SERVICE)?;
            std::str::from_utf8(tail)
                .map_err(|_| SERVICE)?
                .strip_suffix('\n')
                .ok_or(SERVICE)?
        };
        ensure(
            !inherited.contains(['\r', '\n', '\0']) && inherited.len() < 16384,
            SERVICE,
        )?;
        self.overrides
            .set(inherited.to_owned())
            .map_err(|_| SERVICE)?;
        ensure(!busy_process()?, BUSY)
    }
}
fn processes() -> Result<Vec<(PathBuf, String)>> {
    let mut result = vec![];
    for dir in fs::read_dir("/proc").map_err(|_| BUSY)? {
        let path = dir.map_err(|_| BUSY)?.path();
        if !path
            .file_name()
            .unwrap()
            .as_encoded_bytes()
            .iter()
            .all(u8::is_ascii_digit)
        {
            continue;
        }
        if let Ok(name) = fs::read_to_string(path.join("comm")) {
            result.push((path, name.trim().to_ascii_lowercase()));
        }
    }
    Ok(result)
}
// CSP renames the main thread once the simulator has loaded.
fn simulator(name: &str) -> bool {
    matches!(name, "acs.exe" | "acs_x86.exe" | "ac: main thread")
}
fn game_running() -> Result<bool> {
    Ok(processes()?.iter().any(|(_, n)| simulator(n)))
}
// On a desktop restart the process that dispatched Practice can outlive the lock.
fn busy_process() -> Result<bool> {
    for (path, name) in processes()? {
        if simulator(&name) {
            return Ok(true);
        }
        if name == "steam-runtime-l" {
            let cmd = fs::read(path.join("cmdline")).unwrap_or_default();
            if cmd
                .split(|b| *b == 0)
                .any(|arg| arg == b"--inside-app=244210")
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
fn status(store: &Store, route: &Route) -> Result<Value> {
    let Some(r) = store.record()? else {
        return Ok(json!({"phase":"idle"}));
    };
    let active = store.lock.try_lock().is_err() || busy_process()?;
    let phase = if active {
        r.phase.as_str()
    } else {
        match r.phase.as_str() {
            "prepared" | "dispatched" | "running" | "timeout" => "interrupted",
            p => p,
        }
    };
    let conflict = if !active && phase != "restored" {
        store.check(&r).err()
    } else {
        None
    };
    let recovery = if conflict.is_some() && settings::closed()? {
        store.conflict_review(&r).ok().map(|(_, token)| token)
    } else {
        None
    };
    let csp_failed = phase == "failed"
        && store
            .directory()
            .join("current.json")
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|end| mods::startup_status(&store.target, &route.game, Some((&r.key, end))))
            == Some("failed");
    Ok(
        json!({"recovery":recovery,"cspFailed":csp_failed,"online":r.online,"phase":phase,"key":r.key,"label":r.label,"active":active,"conflict":conflict,"target":store.target,"directory":store.directory()}),
    )
}

fn finish(store: &Store, key: &str, restore: bool) -> Result<Value> {
    store.acquire()?;
    ensure(!busy_process()?, BUSY)?;
    let mut r = store.record()?.ok_or(STALE)?;
    ensure(
        r.key == key && r.phase != "restored" && (restore || (!r.online && r.phase == "exited")),
        STALE,
    )?;
    store.finish(&mut r, restore)?;
    Ok(json!({"phase":r.phase}))
}
fn observe(store: Store, mut r: Record, mut child: std::process::Child) {
    let start = Instant::now();
    let mut observation = Observation::default();
    loop {
        let running = game_running().ok();
        if let Some(phase) = observation.update(start.elapsed(), running) {
            r.phase = phase.into();
            let _ = store.save(&r);
        }
        match child.try_wait() {
            Ok(None) => thread::sleep(Duration::from_millis(500)),
            result => {
                let success = result.ok().flatten().map(|code| code.success());
                r.phase = observation.finish(success, running).into();
                let _ = store.save(&r);
                if r.online
                    && running == Some(false)
                    && success.is_some()
                    && busy_process() == Ok(false)
                {
                    let _ = store.finish(&mut r, true);
                }
                break;
            }
        }
    }
}

#[derive(Default)]
struct Observation {
    seen: bool,
    expired: bool,
}
impl Observation {
    fn update(&mut self, elapsed: Duration, running: Option<bool>) -> Option<&'static str> {
        if self.seen {
            return None;
        }
        let expired_now = !self.expired && elapsed >= Duration::from_secs(120);
        self.expired |= expired_now;
        if running == Some(true) {
            self.seen = true;
            return Some(if self.expired { "late" } else { "running" });
        }
        expired_now.then_some("timeout")
    }
    fn finish(&self, success: Option<bool>, running: Option<bool>) -> &'static str {
        match success {
            Some(false) => "failed",
            Some(true) if self.seen && !self.expired && running == Some(false) => "exited",
            _ => "uncertain",
        }
    }
}

fn menu_ready(log: &str) -> bool {
    log.lines()
        .rev()
        .find_map(|line| {
            if line.contains(" : Received UIReady") {
                Some(true)
            } else if line.contains(" : Loading theme URL:")
                || line.contains(" > exit ")
                || line.contains(" : Close requested")
            {
                Some(false)
            } else {
                None
            }
        })
        .unwrap_or(false)
}

fn launcher_ready(store: &Store, since: u64) -> Result<bool> {
    ensure(!busy_process()?, BUSY)?;
    if !processes()?
        .iter()
        .any(|(_, n)| matches!(n.as_str(), "assettocorsa.ex" | "assettocorsa.exe"))
    {
        return Ok(false);
    }
    let path = store
        .target
        .parent()
        .and_then(|p| p.parent())
        .ok_or(SETUP)?
        .join("logs/launcher.log");
    if direct(&path).is_err() {
        return Ok(false);
    }
    let Ok(meta) = path.metadata() else {
        return Ok(false);
    };
    if !meta.is_file()
        || meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .is_none_or(|d| d.as_millis() < u128::from(since))
    {
        return Ok(false);
    }
    use std::io::Read;
    let mut buf = Vec::new();
    let Ok(file) = fs::File::open(path) else {
        return Ok(false);
    };
    file.take(1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|_| SERVICE)?;
    Ok(menu_ready(&String::from_utf8_lossy(&buf)))
}

fn execute(lib: Library, action: Action) -> Result<Value> {
    ensure(!cfg!(feature = "synthetic-library"), SETUP)?;
    if matches!(action, Action::Invitation) {
        return Ok(json!(online::initial()));
    }
    if let Action::Open { page } = action {
        let mut cmd = match page.as_str() {
            "wheel" => Command::new("/usr/bin/oversteer"),
            "sync"
                if std::path::Path::new("/usr/bin/flatpak").is_file()
                    && Command::new("/usr/bin/flatpak")
                        .args(["info", "com.lowfuelmotorsport.LFMApp"])
                        .output()
                        .is_ok_and(|o| o.status.success()) =>
            {
                let mut c = Command::new("/usr/bin/flatpak");
                c.args(["run", "com.lowfuelmotorsport.LFMApp"]);
                c
            }
            "races" | "sync" | "guide" => {
                let mut c = Command::new("/usr/bin/xdg-open");
                c.arg(match page.as_str(){
           "races"=>"https://lowfuelmotorsport.com/racing/official",
           "sync"=>"https://flathub.org/en/apps/com.lowfuelmotorsport.LFMApp",
           _=>"https://support.lowfuelmotorsport.com/hc/lfm/en/articles/join-your-lfm-race-in-acc-assetto-corsa-or-lmu"});
                c
            }
            _ => return Err(STALE.into()),
        };
        let mut child = cmd
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Could not open application.")?;
        thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(Value::Null);
    }
    let route = Route::new()?;
    let mut desktop = lib.desktop.lock().map_err(|_| BUSY)?;
    lib.sync(&mut desktop).map_err(|_| SETUP)?;
    let setup = desktop.setup.as_ref().ok_or(SETUP)?;
    ensure(
        setup.associated() && setup.content() == Some(route.game.join("content")),
        SETUP,
    )?;
    let target = route
        .steam
        .join("steamapps/compatdata/244210/pfx/drive_c/users/steamuser")
        .join("Documents/Assetto Corsa/cfg/race.ini");
    if !matches!(action, Action::Status | Action::Server { .. }) {
        ensure(setup.confirmed_directory(target.parent().ok_or(SETUP)?), "Confirm the current destination in setup first. If it changed, rediscover the installation.")?;
    }
    let store = Store::open(setup.locations.state.join("practice-244210"), target)?;
    let (generation, selection, token, without_csp) = match action {
        Action::Invitation | Action::ToggleFullscreen | Action::Open { .. } => {
            return Err(STALE.into())
        }
        Action::LauncherReady { since } => return Ok(json!(launcher_ready(&store, since)?)),
        Action::StartLauncher | Action::PrepareJoin => {
            let joining = matches!(action, Action::PrepareJoin);
            store.acquire()?;
            ensure(
                !busy_process()?,
                "Assetto Corsa is running or still shutting down. Wait for it to exit.",
            )?;
            if let Some(r) = store.record()? {
                if !matches!(r.phase.as_str(), "restored" | "kept") {
                    if let Err(reason) = store.check(&r) {
                        return Err(format!("Recovery blocked for race.ini. {reason} Open Drive → Check status for the backup location."));
                    }
                    return Err("The previous session needs recovery. Open Drive → Check status and restore your previous settings.".into());
                }
            }
            if processes()?
                .iter()
                .any(|(_, name)| matches!(name.as_str(), "assettocorsa.ex" | "assettocorsa.exe"))
            {
                if joining {
                    return Ok(json!(0));
                }
                return Ok(json!(
                    "Launcher already open. Leave it idle and minimize it when ready."
                ));
            }
            direct(&route.proton)?;
            direct(&route.client)?;
            direct(&route.game.join("AssettoCorsa.exe"))?;
            let since = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| SERVICE)?
                .as_millis() as u64;
            let mut child = Command::new("/usr/bin/steam")
                .args(["-applaunch", "244210"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| SERVICE)?;
            thread::spawn(move || {
                let _ = child.wait();
            });
            if joining {
                return Ok(json!(since));
            }
            return Ok(json!(
                "Steam startup requested. Wait for the main menu, then minimize the launcher."
            ));
        }
        Action::Mods { request } => return mods::run(request, &route.game, &store),
        Action::Server { generation, link } => {
            let snapshot = lib.snapshot(generation).map_err(|_| STALE)?;
            drop(desktop);
            return online::describe(&link, &snapshot.index, &route, &store);
        }
        Action::Join { generation, join } => {
            store.acquire()?;
            let session = lib.session.lock().map_err(|_| BUSY)?;
            ensure(session.summary.phase == Phase::Ready, STALE)?;
            let snapshot = session.snapshot(generation).map_err(|_| STALE)?;
            let symbols =
                mods::build(&route.game) > 0 && mods::symbols_active(&route.game, &route.proton)?;
            let r = online::prepare(join, &snapshot.index, &route, &store)?;
            return dispatch(&route, store, r, false, symbols);
        }
        Action::Settings { group, request } => {
            return settings::run(group, request, &store, &route.game)
        }
        Action::RecoverOnline { token } => {
            store.acquire()?;
            ensure(settings::closed()?, BUSY)?;
            store.recover_online(&token)?;
            return Ok(json!({"phase":"restored"}));
        }
        Action::Status => return status(&store, &route),
        Action::Restore { key } => return finish(&store, &key, true),
        Action::Keep { key } => return finish(&store, &key, false),
        Action::Preview {
            generation,
            selection,
            without_csp,
        } => (generation, selection, None, without_csp),
        Action::Start {
            generation,
            selection,
            token,
            without_csp,
        } => (generation, selection, Some(token), without_csp),
    };
    store.acquire()?;
    if let Some(r) = store.record()? {
        ensure(
            matches!(r.phase.as_str(), "restored" | "kept"),
            "Resolve your previous session before starting.",
        )?;
    }
    let session = lib.session.lock().map_err(|_| BUSY)?;
    ensure(session.summary.phase == Phase::Ready, STALE)?;
    let snapshot = session.snapshot(generation).map_err(|_| STALE)?;
    selection.validate(&snapshot.index)?;
    route.ready(&selection)?;
    let symbols = !without_csp
        && mods::build(&route.game) > 0
        && mods::symbols_active(&route.game, &route.proton)?;
    let (stamp, b) = store.snapshot()?;
    let data = selection.preview(&b)?;
    let expected = store.token(&stamp, &(generation, &selection, without_csp, symbols))?;
    let Some(token) = token else {
        return Ok(json!({"token":expected,"target":store.target}));
    };
    ensure(token == expected, STALE)?;
    let label = format!(
        "{} / {} · {} (Default) · {} min · {}",
        selection.car, selection.skin, selection.track, selection.minutes, selection.weather
    );
    let label = if without_csp {
        format!("{label} · Without CSP")
    } else {
        label
    };
    let r = store.apply(stamp, &data, label)?;
    dispatch(&route, store, r, without_csp, symbols)
}
// Keep the service's DXVK, Steam and device settings. Only replace DLLs managed by Drive.
fn launch_overrides(inherited: &str, vanilla: bool, symbols: bool) -> String {
    let mut rules: Vec<&str> = inherited
        .split(';')
        .filter(|rule| {
            let name = rule.split('=').next().unwrap_or("").trim();
            !rule.is_empty()
                && !name.eq_ignore_ascii_case("dwrite")
                && !(symbols
                    && (name.eq_ignore_ascii_case("dbghelp")
                        || name.eq_ignore_ascii_case("dbghelp_real")))
        })
        .collect();
    rules.push(if vanilla { "dwrite=b" } else { "dwrite=n,b" });
    if symbols && !vanilla {
        rules.extend(["dbghelp=n,b", "dbghelp_real=n,b"]);
    }
    format!("WINEDLLOVERRIDES={}", rules.join(";"))
}

fn dispatch(
    route: &Route,
    store: Store,
    mut r: Record,
    without_csp: bool,
    symbols: bool,
) -> Result<Value> {
    let key = r.key.clone();
    if game_running()? || !store.check(&r)? {
        return Err(BUSY.into());
    }
    let mut command = route.command();
    let vanilla = without_csp && !r.online;
    if vanilla || symbols || mods::build(&route.game) > 0 {
        let inherited = route.overrides.get().ok_or(SERVICE)?;
        command
            .arg("/usr/bin/env")
            .arg(launch_overrides(inherited, vanilla, symbols));
    }
    let child = match command
        .arg(&route.proton)
        .arg("runinprefix")
        .arg(route.game.join("acs.exe"))
        .stdout(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) if r.online && busy_process() == Ok(false) => {
            store.finish(&mut r, true)?;
            return Err("Server dispatch failed. The original configuration was restored.".into());
        }
        Err(_) => return Err("Dispatch failed. Review recovery.".into()),
    };
    r.phase = "dispatched".into();
    let _ = store.save(&r);
    thread::spawn(move || observe(store, r, child));
    Ok(json!({"key":key,"phase":"dispatched"}))
}
#[tauri::command]
pub(crate) async fn practice(
    window: tauri::WebviewWindow,
    library: tauri::State<'_, Library>,
    action: Action,
) -> Result<Value> {
    if matches!(action, Action::ToggleFullscreen) {
        let current = window.is_fullscreen().map_err(|_| "Window unavailable.")?;
        window
            .set_fullscreen(!current)
            .map_err(|_| "Could not switch fullscreen.")?;
        return Ok(json!(!current));
    }
    let service = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || execute(service, action))
        .await
        .map_err(|_| "Practice unavailable. Check recovery.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waits_for_launcher_menu_and_rejects_old_sessions() {
        assert!(!menu_ready("time : Loading theme URL: True"));
        assert!(menu_ready("time : Received UIReady\r\nmore"));
        assert!(!menu_ready("time : Received UIReady\ntime > exit 1"));
        assert!(!menu_ready(
            "time : Received UIReady\ntime : Loading theme URL: False"
        ));
    }
    #[test]
    fn recognizes_csp_after_the_thread_rename() {
        for name in ["acs.exe", "acs_x86.exe", "ac: main thread"] {
            assert!(simulator(name));
        }
        assert!(!simulator("assettocorsa.ex"));
    }
    #[test]
    fn keeps_proton_graphics_and_steam_overrides() {
        let base = "steam.exe=b;d3d11=n;dxgi=n;dwrite=n,b";
        assert_eq!(
            launch_overrides(base, false, true),
            "WINEDLLOVERRIDES=steam.exe=b;d3d11=n;dxgi=n;dwrite=n,b;dbghelp=n,b;dbghelp_real=n,b"
        );
        assert_eq!(
            launch_overrides(base, true, false),
            "WINEDLLOVERRIDES=steam.exe=b;d3d11=n;dxgi=n;dwrite=b"
        );
        assert_eq!(
            launch_overrides("", false, false),
            "WINEDLLOVERRIDES=dwrite=n,b"
        );
    }
    #[test]
    fn startup_requires_a_fresh_observation() {
        let mut a = Observation::default();
        assert_eq!(a.finish(Some(true), Some(false)), "uncertain");
        assert_eq!(
            a.update(Duration::from_secs(8), Some(true)),
            Some("running")
        );
        assert_eq!(a.finish(Some(true), Some(false)), "exited");
        assert_eq!(a.finish(Some(true), None), "uncertain");
        assert_eq!(a.finish(Some(false), Some(false)), "failed");
        let mut b = Observation::default();
        assert_eq!(
            b.update(Duration::from_secs(120), Some(false)),
            Some("timeout")
        );
        assert_eq!(b.update(Duration::from_secs(121), Some(true)), Some("late"));
        assert_eq!(b.finish(Some(true), Some(false)), "uncertain");
    }
    #[test]
    fn ipc_does_not_take_commands_or_paths() {
        for data in [
            json!({"action":"restore","key":"x","path":"elsewhere"}),
            json!({"action":"start","command":"other"}),
        ] {
            assert!(serde_json::from_value::<Action>(data).is_err());
        }
    }
}
