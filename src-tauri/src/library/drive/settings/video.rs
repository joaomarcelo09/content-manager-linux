use super::*;
pub(super) const FIELDS: &[&str] = &[
    "VIDEO.WIDTH",
    "VIDEO.HEIGHT",
    "VIDEO.FULLSCREEN",
    "VIDEO.VSYNC",
    "VIDEO.FPS_CAP_MS",
    "VIDEO.AASAMPLES",
    "VIDEO.ANISOTROPIC",
    "VIDEO.SHADOW_MAP_SIZE",
    "EFFECTS.FXAA",
    "EFFECTS.SMOKE",
    "EFFECTS.RENDER_SMOKE_IN_MIRROR",
    "EFFECTS.MOTION_BLUR",
    "ASSETTOCORSA.WORLD_DETAIL",
    "ASSETTOCORSA.HIDE_ARMS",
    "ASSETTOCORSA.HIDE_STEER",
    "CUBEMAP.FACES_PER_FRAME",
    "CUBEMAP.SIZE",
    "MIRROR.HQ",
    "MIRROR.SIZE",
    "POST_PROCESS.ENABLED",
    "POST_PROCESS.QUALITY",
    "POST_PROCESS.FILTER",
    "POST_PROCESS.FXAA",
    "POST_PROCESS.GLARE",
    "POST_PROCESS.DOF",
    "POST_PROCESS.HEAT_SHIMMER",
    "POST_PROCESS.RAYS_OF_GOD",
    "SATURATION.LEVEL",
    "CM_LINUX.SCALER",
    "CM_LINUX.FILTER",
    "CM_LINUX.WINDOW",
    "CM_LINUX.REFRESH",
];
pub(super) fn filters(game: &Path) -> Vec<String> {
    let mut names = vec![];
    if let Ok(entries) = fs::read_dir(game.join("system/cfg/ppfilters")) {
        for item in entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        {
            let path = item.path();
            if path.extension().is_some_and(|e| e == "ini") {
                if let Some(name) = path.file_stem().and_then(|s| s.to_str()).filter(|s| {
                    s.len() <= 100
                        && s.trim() == *s
                        && !s.is_empty()
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b" _-&()".contains(&c))
                }) {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names.sort();
    names
}
pub(super) fn fps(value: &str) -> Option<u32> {
    if value == "0" {
        return Some(29);
    } // launcher slider uses 29 for unlimited
    (30..=200).find(|n| format!("{:.6}", 1000. / f64::from(*n)) == value)
}
// Insert only explicitly requested missing keys. The caller validates all names and values.
pub(super) fn complete(bytes: &[u8], fields: &[&str], changes: &Values) -> Result<Vec<u8>> {
    let existing = edit(bytes, fields, &Values::new())?.0;
    let mut text = std::str::from_utf8(bytes).map_err(|_| INVALID)?.to_owned();
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    for (key, value) in changes {
        if existing.contains_key(key) {
            continue;
        }
        let (section, name) = key.split_once('.').ok_or(INVALID)?;
        let header = format!("[{section}]");
        let mut at = 0;
        let mut found = false;
        for line in text.split_inclusive('\n') {
            at += line.len();
            if line
                .trim_start_matches('\u{feff}')
                .trim()
                .eq_ignore_ascii_case(&header)
            {
                found = true;
                break;
            }
        }
        if !found {
            if !text.ends_with('\n') {
                text.push_str(nl)
            }
            text.push_str(&header);
            at = text.len();
        }
        let sep = if text[..at].ends_with('\n') { "" } else { nl };
        text.insert_str(at, &format!("{sep}{name}={value}{nl}"));
    }
    Ok(edit(text.as_bytes(), fields, changes)?.1)
}
pub(super) fn launcher(guard: &Store) -> Result<Store> {
    let folder = guard.target.parent().ok_or(INVALID)?;
    let paired = Store::open(
        guard.directory().join("launcher.ini"),
        folder.join("launcher.ini"),
    )?;
    paired.acquire()?;
    Ok(paired)
}
pub(super) fn sync(guard: &Store, expected: &store::Stamp, value: &str, key: &str) -> Result<()> {
    let paired = launcher(guard)?;
    let (stamp, bytes) = paired.snapshot()?;
    ensure(&stamp == expected, CHANGED)?;
    let fields = ["SAVED.FPS_CAP"];
    let changes = Values::from([(fields[0].into(), fps(value).ok_or(INVALID)?.to_string())]);
    let updated = complete(&bytes, &fields, &changes)?;
    if bytes != updated {
        let mut record = paired.apply(stamp, &updated, key.into())?;
        paired.finish(&mut record, false)?;
    }
    Ok(())
}
pub(super) fn restore(guard: &Store, key: &str) -> Result<()> {
    let paired = launcher(guard)?;
    if let Some(mut r) = paired
        .record()?
        .filter(|r| r.label == key && r.phase != "restored")
    {
        paired.finish(&mut r, true)?;
    }
    Ok(())
}
#[test]
fn limits_and_insertion() {
    assert_eq!(fps("25.000000"), Some(40));
    assert_eq!(fps("0"), Some(29));
    assert_eq!(fps("NaN"), None);
    let edits = Values::from([
        ("CM_LINUX.SCALER".into(), "fit".into()),
        ("VIDEO.FPS_CAP_MS".into(), "25.000000".into()),
    ]);
    let new = complete(b"[VIDEO]\r\nWIDTH=1600", FIELDS, &edits).unwrap();
    assert_eq!(
        new,
        b"[VIDEO]\r\nFPS_CAP_MS=25.000000\r\nWIDTH=1600\r\n[CM_LINUX]\r\nSCALER=fit\r\n"
    );
}
