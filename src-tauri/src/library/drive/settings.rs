mod csp;
mod video;
use super::{
    busy_process, processes,
    store::{self, ensure, Result, Store},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

type Values = BTreeMap<String, String>;
const INVALID: &str = "Unsupported or missing setting. Load the current game configuration again.";
const CURVE:&str="Use a .lut file with 2–4096 input|output pairs from 0 to 1. Inputs must increase from 0 to 1 and output must not decrease.";
const CHANGED: &str = "The configuration changed. Reload before saving.";
#[derive(Deserialize, Copy, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Group {
    Controls,
    Feedback,
    Audio,
    Video,
    Exposure,
    Assists,
    WeatherFx,
    LightingFx,
    GrassFx,
    ExtraFx,
    Graphics,
    General,
    SmartShadows,
    ParticlesFx,
    ReflectionsFx,
    SmartMirror,
    FakeShadowsFx,
    FfbTweaks,
    TyresFx,
    WindscreenFx,
    BrakediscFx,
    Neck,
    TrackAdjustments,
    Gui,
    DxgiTweaks,
}
impl Group {
    fn file(self) -> &'static str {
        match self {
            Self::Controls => "controls.ini",
            Self::Feedback => "ff_post_process.ini",
            Self::Audio => "audio.ini",
            Self::Video => "video.ini",
            Self::Exposure => "filter.ini",
            Self::Assists => "assists.ini",
            Self::WeatherFx => "weather_fx.ini",
            Self::LightingFx => "lighting_fx.ini",
            Self::GrassFx => "grass_fx.ini",
            Self::ExtraFx => "extra_fx.ini",
            Self::Graphics => "graphics_adjustments.ini",
            Self::General => "general.ini",
            Self::SmartShadows => "smart_shadows.ini",
            Self::ParticlesFx => "particles_fx.ini",
            Self::ReflectionsFx => "reflections_fx.ini",
            Self::SmartMirror => "smart_mirror.ini",
            Self::FakeShadowsFx => "fake_shadows_fx.ini",
            Self::FfbTweaks => "ffb_tweaks.ini",
            Self::TyresFx => "tyres_fx.ini",
            Self::WindscreenFx => "windscreen_fx.ini",
            Self::BrakediscFx => "brakedisc_fx.ini",
            Self::Neck => "neck.ini",
            Self::TrackAdjustments => "track_adjustments.ini",
            Self::Gui => "gui.ini",
            Self::DxgiTweaks => "dxgi_tweaks.ini",
        }
    }
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Controls => &[
                "HEADER.INPUT_METHOD",
                "STEER.JOY",
                "STEER.AXLE",
                "THROTTLE.JOY",
                "THROTTLE.AXLE",
                "BRAKES.JOY",
                "BRAKES.AXLE",
                "STEER.LOCK",
                "STEER.FF_GAIN",
                "STEER.FILTER_FF",
                "FF_TWEAKS.MIN_FF",
                "FF_ENHANCEMENT.CURBS",
                "FF_ENHANCEMENT.ROAD",
                "FF_ENHANCEMENT.SLIPS",
                "FF_ENHANCEMENT.ABS",
                "FF_ENHANCEMENT_2.UNDERSTEER",
                "BRAKES.GAMMA",
            ],
            Self::Feedback => &["HEADER.TYPE", "HEADER.ENABLED", "GAMMA.VALUE", "LUT.CURVE"],
            Self::Audio => &[
                "LEVELS.MASTER",
                "LEVELS.ENGINE",
                "LEVELS.TYRES",
                "LEVELS.WIND",
                "LEVELS.OPPONENTS",
                "LEVELS.MUSIC",
                "LEVELS.UISOUNDS",
                "LEVELS.SURFACES",
            ],
            Self::Video => video::FIELDS,
            Self::Exposure => &[
                "AUTO_EXPOSURE.ENABLED",
                "AUTO_EXPOSURE.TARGET",
                "TONEMAPPING.EXPOSURE",
            ],
            Self::Assists => &[
                "ASSISTS.IDEAL_LINE",
                "ASSISTS.AUTO_BLIP",
                "ASSISTS.AUTO_SHIFTER",
                "ASSISTS.AUTO_CLUTCH",
                "ASSISTS.ABS",
                "ASSISTS.TRACTION_CONTROL",
                "ASSISTS.STABILITY_CONTROL",
            ],
            _ => &[],
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Operation {
    Load,
    Save {
        revision: String,
        changes: Values,
        curve: Option<String>,
    },
    Restore {
        key: String,
    },
    Curve {
        name: String,
    },
}
fn valid_filename(name: &str) -> bool {
    name.len() > 4
        && name.len() <= 128
        && name.to_ascii_lowercase().ends_with(".lut")
        && !name.starts_with(['.', ' '])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_ .-()".contains(&b))
}
fn validate(field: &str, value: &str) -> bool {
    if value.len() > 128 || value.is_empty() {
        return false;
    }
    let number = |low: f64, high: f64| {
        value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && value
                .parse::<f64>()
                .is_ok_and(|x| (low..=high).contains(&x))
    };
    let integer = |low: u32, high: u32| {
        value
            .parse::<u32>()
            .is_ok_and(|n| (low..=high).contains(&n) && n.to_string() == value)
    };
    match field {
        "HEADER.INPUT_METHOD"
        | "STEER.JOY"
        | "STEER.AXLE"
        | "THROTTLE.JOY"
        | "THROTTLE.AXLE"
        | "BRAKES.JOY"
        | "BRAKES.AXLE" => false,
        "STEER.LOCK" => integer(90, 1080),
        "BRAKES.GAMMA" | "GAMMA.VALUE" => number(0.5, 4.0),
        "HEADER.TYPE" => matches!(value, "GAMMA" | "LUT"),
        "LUT.CURVE" => valid_filename(value),
        "AUTO_EXPOSURE.TARGET" => number(0.01, 1.0),
        "TONEMAPPING.EXPOSURE" => number(0.01, 2.0),
        "VIDEO.FPS_CAP_MS" => video::fps(value).is_some(),
        "CM_LINUX.SCALER" => matches!(value, "auto" | "fit" | "fill" | "stretch" | "integer"),
        "CM_LINUX.FILTER" => matches!(value, "linear" | "nearest" | "fsr" | "nis"),
        "CM_LINUX.WINDOW" => matches!(value, "fullscreen" | "borderless" | "windowed"),
        "CM_LINUX.REFRESH" => value == "0" || integer(30, 360),
        "VIDEO.AASAMPLES" => matches!(value, "1" | "2" | "4"),
        "VIDEO.ANISOTROPIC" => matches!(value, "0" | "1" | "2" | "4" | "8" | "16"),
        "VIDEO.SHADOW_MAP_SIZE" => matches!(value, "512" | "1024" | "2048" | "4096"),
        "CUBEMAP.SIZE" => matches!(value, "0" | "512" | "1024" | "2048"),
        "MIRROR.SIZE" => matches!(value, "0" | "512" | "1024"),
        "EFFECTS.FXAA" | "CUBEMAP.FACES_PER_FRAME" => integer(0, 6),
        "ASSETTOCORSA.WORLD_DETAIL" | "POST_PROCESS.QUALITY" => integer(0, 5),
        "POST_PROCESS.GLARE" | "POST_PROCESS.DOF" | "EFFECTS.SMOKE" => integer(0, 5),
        "EFFECTS.MOTION_BLUR" => integer(0, 12),
        "SATURATION.LEVEL" => integer(0, 120),
        "VIDEO.WIDTH" => integer(640, 7680),
        "VIDEO.HEIGHT" => integer(480, 4320),
        "ASSISTS.ABS" | "ASSISTS.TRACTION_CONTROL" => integer(0, 2),
        "ASSISTS.STABILITY_CONTROL" => integer(0, 100),
        "STEER.FF_GAIN" | "STEER.FILTER_FF" | "FF_TWEAKS.MIN_FF" => number(0., 1.),
        k if k.starts_with("LEVELS.") || k.starts_with("FF_ENHANCEMENT.") => number(0., 1.),
        _ => integer(0, 1),
    }
}
// Replace only the value span of each requested field, preserving comments and line endings.
pub(super) fn edit(bytes: &[u8], fields: &[&str], changes: &Values) -> Result<(Values, Vec<u8>)> {
    let text = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
    let mut out = String::new();
    let text = if let Some(t) = text.strip_prefix('\u{feff}') {
        out.push('\u{feff}');
        t
    } else {
        text
    };
    let mut sections = HashSet::new();
    let mut section = String::new();
    let mut found = Values::new();
    for line in text.split_inclusive('\n') {
        let raw = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        ensure(
            !raw.chars().any(|c| {
                (c.is_control() && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')
            }),
            INVALID,
        )?;
        let s = raw.trim();
        if s.starts_with('[') {
            section = s
                .split([';', '#'])
                .next()
                .ok_or(INVALID)?
                .trim_end()
                .strip_prefix('[')
                .and_then(|v| v.strip_suffix(']'))
                .ok_or(INVALID)?
                .trim()
                .to_ascii_uppercase();
            ensure(
                !section.is_empty()
                    && !section.contains(['[', ']'])
                    && sections.insert(section.clone()),
                INVALID,
            )?;
        } else if !s.is_empty() && !s.starts_with([';', '#']) {
            let (key, val) = raw.split_once('=').ok_or(INVALID)?;
            let key = format!("{}.{}", section, key.trim().to_ascii_uppercase());
            if fields.contains(&key.as_str()) {
                let part = val.split([';', '#']).next().unwrap_or("");
                let old = part.trim();
                ensure(found.insert(key.clone(), old.into()).is_none(), INVALID)?;
                if let Some(new) = changes.get(&key) {
                    let start = raw.len() - val.len() + part.len() - part.trim_start().len();
                    out.push_str(&raw[..start]);
                    out.push_str(new);
                    out.push_str(&line[start + old.len()..]);
                    continue;
                }
            }
        }
        out.push_str(line)
    }
    ensure(changes.keys().all(|k| found.contains_key(k)), INVALID)?;
    Ok((found, out.into_bytes()))
}
fn curve(bytes: &[u8]) -> Result<Vec<[f64; 2]>> {
    ensure(bytes.len() <= 131072, CURVE)?;
    let mut points = Vec::<[f64; 2]>::new();
    for line in std::str::from_utf8(bytes)
        .map_err(|_| CURVE)?
        .trim_start_matches('\u{feff}')
        .lines()
    {
        let line = line.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        let (x, y) = line.split_once('|').ok_or(CURVE)?;
        let number = |s: &str| {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| (0.0..=1.).contains(v))
                .ok_or(CURVE)
        };
        let [x, y] = [number(x)?, number(y)?];
        ensure(
            points.len() < 4096
                && points
                    .last()
                    .map_or(x == 0., |[px, py]| x > *px && y >= *py),
            CURVE,
        )?;
        points.push([x, y]);
    }
    ensure(
        points.len() >= 2 && points.last().is_some_and(|[x, _]| *x == 1.),
        CURVE,
    )?;
    Ok(points)
}
fn install_curve(folder: &Path, data: &str) -> Result<String> {
    let points = curve(data.as_bytes())?;
    let text = points
        .iter()
        .map(|[x, y]| format!("{x}|{y}\r\n"))
        .collect::<String>();
    let bytes = text.as_bytes();
    ensure(bytes.len() <= 131072, CURVE)?;
    let name = format!("cm-{}.lut", &store::hash(bytes)[..20]);
    let path = folder.join(&name);
    store::direct(folder)?;
    if !path.try_exists().map_err(|_| CURVE)? {
        store::write_new(&path, bytes, 0o600)?;
        fs::File::open(folder)
            .and_then(|d| d.sync_all())
            .map_err(|_| CURVE)?;
    }
    ensure(store::read(&path)?.1 == bytes, CURVE)?;
    Ok(name)
}
pub(super) fn closed() -> Result<bool> {
    Ok(!busy_process()?
        && !processes()?
            .iter()
            .any(|(_, name)| matches!(name.as_str(), "assettocorsa.ex" | "assettocorsa.exe")))
}
pub(super) fn run(group: Group, op: Operation, guard: &Store, game: &Path) -> Result<Value> {
    guard.acquire()?;
    let extension = game.join("extension/config");
    let module = group.fields().is_empty();
    let filter_folder = game.join("system/cfg/ppfilters");
    let selected_filter = if matches!(group, Group::Exposure) {
        let (_, bytes) = store::read(&guard.target.parent().ok_or(INVALID)?.join("video.ini"))?;
        let values = edit(&bytes, video::FIELDS, &Values::new())?.0;
        let name = values.get("POST_PROCESS.FILTER").ok_or(INVALID)?;
        ensure(
            video::filters(game).contains(name),
            "Select an installed post-processing filter in Video first.",
        )?;
        Some(format!("{name}.ini"))
    } else {
        None
    };
    let folder = if selected_filter.is_some() {
        &filter_folder
    } else if module {
        ensure(
            super::mods::build(game) == 3465,
            "This settings catalog requires CSP 0.2.11 (build 3465).",
        )?;
        &extension
    } else {
        guard.target.parent().ok_or(INVALID)?
    };
    store::direct(folder)?;
    let file = selected_filter.as_deref().unwrap_or_else(|| group.file());
    let state = if selected_filter.is_some() {
        format!("ppfilter-{file}")
    } else {
        file.to_string()
    };
    let store = Store::open(guard.directory().join(state), folder.join(file))?;
    store.acquire()?;
    let (stamp, bytes) = store.snapshot()?;
    let controls = if module {
        csp::controls(file, &bytes)?
    } else {
        BTreeMap::new()
    };
    let keys = controls.keys().copied().collect::<Vec<_>>();
    let fields = if module {
        keys.as_slice()
    } else {
        group.fields()
    };
    let video = matches!(group, Group::Video);
    let paired = if video {
        Some(video::launcher(guard)?.snapshot()?.0)
    } else {
        None
    };
    let filters = if video { video::filters(game) } else { vec![] };
    let revision = store.token(&stamp, &(file, &paired))?;
    let record = store.record()?;
    let writable = closed()?
        && guard
            .record()?
            .is_none_or(|r| matches!(r.phase.as_str(), "restored" | "kept"));
    match op {
        Operation::Load => {
            let (values, _) = edit(&bytes, fields, &Values::new())?;
            let mut curves = vec![];
            if matches!(group, Group::Feedback) {
                for item in fs::read_dir(folder).map_err(|_| INVALID)?.flatten() {
                    let name = item.file_name().to_string_lossy().into_owned();
                    if valid_filename(&name) && item.file_type().is_ok_and(|t| t.is_file()) {
                        curves.push(name);
                    }
                }
                curves.sort();
            }
            let mut conflict = None;
            let mut restore = None;
            let mut pending = false;
            if let Some(r) = record.filter(|r| r.phase != "restored") {
                pending = r.phase != "kept";
                match store.check(&r) {
                    Ok(_) => restore = Some(r.key),
                    Err(e) => conflict = Some(e),
                }
            }
            Ok(
                json!({"controls":controls,"filters":filters,"file":file,"values":values,"curves":curves,"revision":revision,"writable":writable,"restore":restore,"conflict":conflict,"pending":pending}),
            )
        }
        Operation::Curve { name } => {
            ensure(
                matches!(group, Group::Feedback) && valid_filename(&name),
                CURVE,
            )?;
            Ok(json!(curve(&store::read(&folder.join(name))?.1)?))
        }
        Operation::Restore { key } => {
            ensure(
                writable,
                "Close Assetto Corsa and the launcher before restoring.",
            )?;
            let mut r = record.ok_or(CHANGED)?;
            ensure(r.key == key && r.phase != "restored", CHANGED)?;
            store.check(&r)?;
            if video {
                video::restore(guard, &r.key)?;
            }
            store.finish(&mut r, true)?;
            Ok(Value::Null)
        }
        Operation::Save {
            revision: expected,
            mut changes,
            curve: import,
        } => {
            ensure(
                writable,
                "Exit the simulator and launcher before saving settings.",
            )?;
            ensure(expected == revision, CHANGED)?;
            ensure(
                changes.iter().all(|(k, v)| {
                    if module {
                        return controls.get(k.as_str()).is_some_and(|f| f.accepts(v));
                    }
                    fields.contains(&k.as_str())
                        && if k == "POST_PROCESS.FILTER" {
                            filters.contains(v)
                        } else {
                            validate(k, v)
                        }
                }),
                INVALID,
            )?;
            if let Some(data) = import {
                ensure(
                    matches!(group, Group::Feedback)
                        && changes.get("HEADER.TYPE").is_some_and(|v| v == "LUT")
                        && changes.get("HEADER.ENABLED").is_some_and(|v| v == "1"),
                    CURVE,
                )?;
                let (existing, _) = edit(&bytes, fields, &changes)?;
                ensure(existing.contains_key("LUT.CURVE"), INVALID)?;
                ensure(
                    record
                        .as_ref()
                        .is_none_or(|r| matches!(r.phase.as_str(), "kept" | "restored")),
                    CHANGED,
                )?;
                changes.insert("LUT.CURVE".into(), install_curve(folder, &data)?);
            }
            let fps = changes.get("VIDEO.FPS_CAP_MS").cloned();
            let (mut values, data) = if video {
                (
                    Values::new(),
                    video::complete(&bytes, group.fields(), &changes)?,
                )
            } else {
                edit(&bytes, fields, &changes)?
            };
            values.extend(changes);
            if matches!(group, Group::Feedback)
                && values.get("HEADER.ENABLED").is_some_and(|v| v == "1")
                && values.get("HEADER.TYPE").is_some_and(|v| v == "LUT")
            {
                let name = values.get("LUT.CURVE").ok_or(CURVE)?;
                ensure(valid_filename(name), CURVE)?;
                curve(&store::read(&folder.join(name))?.1)?;
            }
            ensure(closed()?, CHANGED)?;
            ensure(bytes != data, "These settings are already saved.")?;
            let mut r = store.apply(stamp, &data, file.into())?;
            if let (Some(cap), Some(prior)) = (fps, paired) {
                if let Err(error) = video::sync(guard, &prior, &cap, &r.key) {
                    video::restore(guard, &r.key)?;
                    store.finish(&mut r, true)?;
                    return Err(error);
                }
            }
            store.finish(&mut r, false)?;
            Ok(Value::Null)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits() {
        assert!(curve(b"0|0\n0.5|0.7\n1|1").is_ok());
        for invalid in [
            "0|0\n1|NaN",
            "0|0\n0|1",
            "0|1\n1|0",
            "0|0\n1|2",
            "0|0\n.8|1",
        ] {
            assert!(curve(invalid.as_bytes()).is_err())
        }
        assert!(!valid_filename("../file.lut"));
        assert!(!validate("STEER.FF_GAIN", "1.1"));
        assert!(!validate("STEER.JOY", "2"));
    }
    #[test]
    fn preserves_comments() {
        assert!(edit(
            b"[AIRYDISC] ; inline heading comment\r\n",
            &[],
            &Values::new()
        )
        .is_ok());
        let input = b"\xef\xbb\xbf[STEER] \r\nFF_GAIN = 1  ; value\r\nOTHER=4\n";
        let fields = Group::Controls.fields();
        let changes = Values::from([("STEER.FF_GAIN".into(), "0.5".into())]);
        assert_eq!(
            edit(input, fields, &changes).unwrap().1,
            b"\xef\xbb\xbf[STEER] \r\nFF_GAIN = 0.5  ; value\r\nOTHER=4\n"
        );
        assert!(edit(b"[STEER]\nFF_GAIN=1\nff_gain=0", fields, &changes).is_err())
    }
}

#[test]
#[ignore = "Integration check on temporary copies of local AC settings with the launcher closed"]
fn copied_settings() {
    use std::{os::unix::fs::DirBuilderExt, time::SystemTime};
    let apps = std::path::PathBuf::from(std::env::var_os("CM_TEST_APPS").unwrap());
    let source = apps.join("common/assettocorsa");
    let cfg =
        apps.join("compatdata/244210/pfx/drive_c/users/steamuser/Documents/Assetto Corsa/cfg");
    let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
        "cm-settings-{}",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap()
        }
    }
    let _cleanup = Temp(root.clone());
    for file in ["video.ini", "launcher.ini"] {
        fs::copy(cfg.join(file), root.join(file)).unwrap();
    }
    for file in [
        "dwrite.dll",
        "extension/config/data_manifest.ini",
        "extension/config/grass_fx.ini",
        "system/cfg/ppfilters/default_dark.ini",
    ] {
        let dest = root.join(file);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(source.join(file), dest).unwrap();
    }
    let call = |group, op| {
        run(
            group,
            op,
            &Store::open(root.join("state"), root.join("race.ini")).unwrap(),
            &root,
        )
        .unwrap()
    };
    for (group, key, choices, file) in [
        (
            Group::Video,
            "VIDEO.FPS_CAP_MS",
            ["20.000000", "25.000000"],
            "video.ini",
        ),
        (
            Group::GrassFx,
            "BASIC.QUALITY",
            ["1", "2"],
            "extension/config/grass_fx.ini",
        ),
        (
            Group::Exposure,
            "AUTO_EXPOSURE.TARGET",
            ["0.33", "0.25"],
            "system/cfg/ppfilters/default_dark.ini",
        ),
    ] {
        let before = fs::read(root.join(file)).unwrap();
        let launcher = fs::read(root.join("launcher.ini")).unwrap();
        let data = call(group, Operation::Load);
        let value = choices.iter().find(|v| data["values"][key] != **v).unwrap();
        let mut changes = Values::from([(key.to_owned(), value.to_string())]);
        if matches!(group, Group::Video) {
            changes.insert("CM_LINUX.SCALER".into(), "fit".into());
        }
        call(
            group,
            Operation::Save {
                revision: data["revision"].as_str().unwrap().into(),
                changes,
                curve: None,
            },
        );
        let changed = call(group, Operation::Load);
        assert_eq!(changed["values"][key], *value);
        if matches!(group, Group::Video) {
            let bytes = fs::read(root.join("launcher.ini")).unwrap();
            assert_eq!(
                edit(&bytes, &["SAVED.FPS_CAP"], &Values::new()).unwrap().0["SAVED.FPS_CAP"],
                video::fps(value).unwrap().to_string()
            );
        }
        call(
            group,
            Operation::Restore {
                key: changed["restore"].as_str().unwrap().into(),
            },
        );
        assert!(fs::read(root.join(file)).unwrap() == before);
        assert!(fs::read(root.join("launcher.ini")).unwrap() == launcher);
    }
}
