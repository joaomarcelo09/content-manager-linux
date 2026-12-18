mod penalty;
use super::{
    settings::closed,
    store::{self, direct, ensure, Result, Store},
};
pub(super) use penalty::active as penalty_active;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashSet},
    fs::{self, File},
    io::{Read, Seek},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};
use zip::ZipArchive;
const CSP: &str = "0729ccaebb403a7a6d1c40516990da8116cb5f56eea4c1fe0bdd29863a5a6ffb";
// The LFM Supra includes four CSP display scripts and two DDS mask archives.
// Never authorize scripts by extension or by the user-controlled package name.
const SUPRA: &str = "67004a8ce96795dff19013c2f4fe04e1d26198d1b214c407b68d8652cf8ce295";
const SUPRA_ROOT: &str = "content/cars/lfm_toyota_supra_gt4_cup_evo";
const BAD:&str="Choose a trusted ZIP or 7z containing content/cars/<id> or content/tracks/<id>. Unsafe paths, scripts, links, duplicates and oversized packages are blocked.";
const FAIL:&str="Mod files changed, already exist or are inaccessible. Existing content will not be overwritten.";
const DOWNLOAD:&str="Could not verify the official CSP 0.2.11 ZIP. Check the network or download it from acstuff.club.";
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Operation {
    List,
    WineMapping { restore: bool },
    Inspect { name: String },
    Install { name: String, digest: String },
    Toggle { key: String, enabled: bool },
}
#[derive(Serialize, Deserialize)]
struct Package {
    title: String,
    key: String,
    roots: Vec<(String, u64, u64)>,
}
fn supported(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".zip") || lower.ends_with(".7z")
}

// Convert to a private, unlinked ZIP stream. No archive paths are written
// to the game until plan() has checked the same rules as a native ZIP.
fn seven_zip(mut input: File, state: &Path) -> Result<File> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::Stdio;
    let mut signature = [0; 6];
    input.read_exact(&mut signature).map_err(|_| BAD)?;
    ensure(signature == [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c], BAD)?;
    input.rewind().map_err(|_| BAD)?;
    let path = state.join(format!(".convert-{}", std::process::id()));
    let mut out = File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|_| FAIL)?;
    fs::remove_file(path).map_err(|_| FAIL)?;
    let mut child = Command::new("/usr/bin/bsdtar")
        .args([
            "-cf",
            "-",
            "--format",
            "zip",
            "--options",
            "zip:compression=store",
            "-s",
            ",^[^./][^/]*/content/,content/,",
            "@-",
        ])
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install libarchive (bsdtar) to open 7z files.")?;
    let limit = 8_589_934_592;
    let result = std::io::copy(
        &mut child.stdout.take().ok_or(FAIL)?.take(limit + 1),
        &mut out,
    );
    if !matches!(result,Ok(n) if n<=limit) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(BAD.into());
    }
    ensure(child.wait().map_err(|_| BAD)?.success(), BAD)?;
    out.flush().map_err(|_| FAIL)?;
    out.rewind().map_err(|_| FAIL)?;
    Ok(out)
}
fn local(name: &str) -> Result<PathBuf> {
    ensure(
        name.len() <= 255
            && !name.starts_with('.')
            && !name.contains(['/', '\\'])
            && supported(name),
        BAD,
    )?;
    let p = downloads()?.join(name);
    direct(&p)?;
    ensure(p.is_file(), BAD)?;
    Ok(p)
}
fn downloads() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("HOME").ok_or(BAD)?).join("Downloads"))
}
fn digest(file: &mut File) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let mut buffer = [0; 65536];
    let mut len = 0u64;
    loop {
        let n = file.read(&mut buffer).map_err(|_| BAD)?;
        if n == 0 {
            break;
        }
        len += n as u64;
        ensure(len <= 4_294_967_296, BAD)?;
        h.update(&buffer[..n]);
    }
    ensure(len <= 4_294_967_296, BAD)?;
    file.rewind().map_err(|_| BAD)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
pub(super) fn build(game: &Path) -> u32 {
    let manifest = game.join("extension/config/data_manifest.ini");
    let dll = game.join("dwrite.dll");
    if !dll.is_file() || direct(&dll).is_err() {
        return 0;
    }
    let Ok((_, b)) = store::read(&manifest) else {
        return 0;
    };
    String::from_utf8_lossy(&b)
        .lines()
        .find_map(|l| l.strip_prefix("SHADERS_PATCH_BUILD=")?.trim().parse().ok())
        .unwrap_or_default()
}
fn allowed(root: &str, csp: bool) -> bool {
    if csp {
        return matches!(root, "dwrite.dll" | "extension");
    }
    let mut p = root.split('/');
    matches!((p.next(),p.next(),p.next(),p.next()),(Some("content"),Some("cars"|"tracks"),Some(id),None) if !id.is_empty()&&id.len()<=180&&!id.starts_with('.')&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_ .()".contains(&b)))
}
// Accept one common packaging folder above content, preserving all original path checks.
fn wrapper(archive: &ZipArchive<impl Read + Seek>) -> Option<String> {
    let mut files = archive.file_names().filter(|n| !n.ends_with('/'));
    let (outer, child) = files.next()?.split_once('/')?;
    if !child.starts_with("content/") {
        return None;
    }
    let prefix = format!("{outer}/content/");
    files
        .all(|n| n.starts_with(&prefix))
        .then(|| format!("{outer}/"))
}
// A bare car needs a single common folder, UI metadata, physics and a model.
// Both inspection and extraction derive the destination from the same archive.
fn bare_car(archive: &ZipArchive<impl Read + Seek>) -> bool {
    let mut root = None;
    let (mut ui, mut physics, mut model) = (false, false, false);
    for name in archive.file_names().filter(|n| !n.ends_with('/')) {
        let Some((id, path)) = name.split_once('/') else {
            return false;
        };
        if id == "content" || *root.get_or_insert(id) != id {
            return false;
        }
        ui |= path == "ui/ui_car.json";
        physics |= matches!(path, "data.acd" | "data/car.ini");
        model |= !path.contains('/') && path.ends_with(".kn5") && path != "collider.kn5";
    }
    ui && physics && model
}
// Some track authors ship alternate racing lines alongside the active files.
// Only skip attributed copies when the real file is present in the same layout.
fn alternative_line(name: &str) -> Option<&str> {
    let (base, author) = name.rsplit_once(" BY ")?;
    (matches!(base.rsplit_once("/ai/")?.1, "fast_lane.ai" | "pit_lane.ai")
        && !author.is_empty()
        && author.len() <= 64
        && author
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_ -".contains(&b)))
    .then_some(base)
}
fn plan(
    archive: &mut ZipArchive<impl Read + Seek>,
    hash: &str,
) -> Result<(Vec<String>, u64, BTreeSet<String>)> {
    let mut skipped = BTreeSet::new();
    let mut required = HashSet::new();
    let mut lines = HashSet::new();
    let csp = hash == CSP;
    let car = bare_car(archive);
    ensure(archive.len() <= 40000, BAD)?;
    let prefix = wrapper(archive).unwrap_or_default();
    let mut paths = HashSet::new();
    let mut models = HashSet::new();
    let mut roots = BTreeSet::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let f = archive.by_index(i).map_err(|_| BAD)?;
        let name = f.name().trim_end_matches('/');
        ensure(
            name.len() <= 512
                && f.enclosed_name().is_some()
                && !name.contains(['\\', ':'])
                && !name.chars().any(char::is_control)
                && name
                    .split('/')
                    .all(|s| !s.is_empty() && !s.starts_with('.') && !s.ends_with(['.', ' ']))
                && paths.insert(name.to_ascii_lowercase())
                && f.unix_mode()
                    .is_none_or(|m| matches!(m & 0o170000, 0 | 0o100000 | 0o040000)),
            BAD,
        )?;
        if f.is_dir() {
            continue;
        }
        let raw = name;
        let mapped;
        let name = if car {
            mapped = format!("content/cars/{name}");
            mapped.as_str()
        } else {
            name.strip_prefix(&prefix).ok_or(BAD)?
        };
        let root = name
            .split('/')
            .take(if csp { 1 } else { 3 })
            .collect::<Vec<_>>()
            .join("/");
        ensure(allowed(&root,csp),"Cannot identify the mod folder. Use content/cars/<id>, content/tracks/<id> or one car folder with ui/ui_car.json, physics and a KN5 model.")?;
        if name.to_ascii_lowercase().ends_with(".kn5") {
            models.insert(root.clone());
        }
        if !csp && root.starts_with("content/tracks/") {
            let alternate = alternative_line(raw);
            if let Some(base) = alternate {
                required.insert(base.to_owned());
            }
            if alternate.is_some() || name.to_ascii_lowercase().ends_with(".pdf") {
                ensure(
                    skipped.len() < 128,
                    "Too many optional files in this package.",
                )?;
                skipped.insert(raw.to_owned());
                continue;
            }
            if raw.ends_with(".ai") {
                lines.insert(raw.to_owned());
            }
        }
        if !csp {
            let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            if matches!(extension.as_str(), "lua" | "zip") {
                ensure(hash==SUPRA && root==SUPRA_ROOT,"This archive includes unrecognized scripts or nested ZIP files. Only the supported LFM Supra package can include these extras.")?;
            }
            ensure(
                name.len() > root.len()
                    && (name.ends_with("/data/semaphore.bak")
                        || matches!(
                            extension.as_str(),
                            "lua"
                                | "zip"
                                | "kn5"
                                | "ini"
                                | "json"
                                | "png"
                                | "jpg"
                                | "jpeg"
                                | "dds"
                                | "bmp"
                                | "tga"
                                | "webp"
                                | "ai"
                                | "aip"
                                | "bank"
                                | "txt"
                                | "vao-patch"
                                | "lut"
                                | "acd"
                                | "rto"
                                | "csv"
                                | "ksanim"
                                | "ttf"
                                | "ogg"
                                | "wav"
                                | "map"
                                | "bin"
                                | "kseditor"
                                | "guid"
                                | "knh"
                                | "ksanim2"
                        )),
                &format!("Unsupported mod file: {name}. No files were installed."),
            )?;
        }
        roots.insert(root);
        total = total.checked_add(f.size()).ok_or(BAD)?;
        ensure(total <= 8589934592, BAD)?;
    }
    ensure(!roots.is_empty() && roots.len() <= 128, BAD)?;
    if !csp {
        for root in &roots {
            ensure(
                models.contains(root),
                "A car or circuit is missing its KN5 model.",
            )?;
        }
    }
    ensure(
        required.is_subset(&lines),
        "An alternate AI line is present without the active .ai file for that layout.",
    )?;
    Ok((roots.into_iter().collect(), total, skipped))
}
fn extract(
    archive: &mut ZipArchive<impl Read + Seek>,
    dir: &Path,
    skipped: &BTreeSet<String>,
) -> Result<()> {
    fs::create_dir(dir).map_err(|_| FAIL)?;
    let prefix = wrapper(archive);
    let car = bare_car(archive);
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|_| BAD)?;
        if entry.is_dir() || skipped.contains(entry.name()) {
            continue;
        }
        let enclosed = entry.enclosed_name().ok_or(BAD)?;
        let relative = if let Some(prefix) = &prefix {
            enclosed.strip_prefix(prefix).map_err(|_| BAD)?
        } else {
            enclosed.as_path()
        };
        let path = if car {
            dir.join("content/cars").join(relative)
        } else {
            dir.join(relative)
        };
        let parent = path.parent().ok_or(BAD)?;
        fs::create_dir_all(parent).map_err(|_| FAIL)?;
        direct(parent)?;
        let mut out = File::create_new(&path).map_err(|_| FAIL)?;
        let size = entry.size();
        ensure(
            std::io::copy(&mut (&mut entry).take(size + 1), &mut out).map_err(|_| BAD)? == size,
            BAD,
        )?;
        out.sync_all().map_err(|_| FAIL)?;
    }
    Ok(())
}
fn move_new(from: &Path, to: &Path) -> Result<()> {
    use std::ffi::CString;
    direct(from)?;
    let parent = to.parent().ok_or(FAIL)?;
    fs::create_dir_all(parent).map_err(|_| FAIL)?;
    direct(parent)?;
    let c = |p: &Path| CString::new(p.as_os_str().as_encoded_bytes()).map_err(|_| FAIL);
    let a = c(from)?;
    let b = c(to)?;
    // SAFETY: both NUL-terminated path buffers live until renameat2 returns.
    ensure(
        unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                a.as_ptr(),
                libc::AT_FDCWD,
                b.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        } == 0,
        FAIL,
    )
}
fn key_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
// Local build of Joakoali/ac-csp-wine-dbghelp 46844f5 for the matching AC and Proton files.
const SYMBOLS: &str = "0c64402eff597458e5efd7be2d913676043b3e7a8fae90f7fb9179009dbbebae";
const HELPER: [(&str, &str); 3] = [
    (
        "dbghelp.dll",
        "9bfe9070827f2f59b61e0c7d6011b7557a6d52cf0ff4757ae6c454c6218479ba",
    ),
    (
        "dbghelp_real.dll",
        "acb12b8dceeb7507aa8a8df42d4d399de78a69154bc6f4f00d4062edc0b103f1",
    ),
    (
        "acs_publics.txt",
        "f043f540f8fc16c8ba7aa663fd8fc6c1202fa392f159602fe40eb51bdf8e38a8",
    ),
];
const REBUILD:&str="CSP symbol helper or its game or Proton files changed. Disable the helper in Mods and rebuild it for this installation.";
fn verified(path: &Path, expected: &str) -> Result<()> {
    direct(path)?;
    ensure(
        path.is_file() && digest(&mut File::open(path).map_err(|_| REBUILD)?)? == expected,
        REBUILD,
    )
}
pub(super) fn symbols_active(game: &Path, proton: &Path) -> Result<bool> {
    if !game
        .join("acs_publics.txt")
        .try_exists()
        .map_err(|_| REBUILD)?
    {
        return Ok(false);
    }
    for (name, hash) in HELPER {
        verified(&game.join(name), hash)?;
    }
    verified(
        &game.join("acs.exe"),
        "0df569c840f8303f7018f7891085e3a4c22cf93fb19327c6a0b85325cea23fd1",
    )?;
    verified(
        &game.join("acs.pdb"),
        "80f5afbba6a83d8bf2e51d26a6f69379f13870808296042fdcc9960dac6a51e4",
    )?;
    verified(
        &proton
            .parent()
            .ok_or(REBUILD)?
            .join("files/lib/wine/x86_64-windows/dbghelp.dll"),
        HELPER[1].1,
    )?;
    verified(
        &game.join("extension/config/data_alt_mapping.ini"),
        STOCK_MAPPING,
    )?;
    Ok(true)
}
fn location(game: &Path, p: &Package, root: &(String, u64, u64)) -> Result<bool> {
    if p.key == penalty::HASH {
        ensure(penalty::allowed(&root.0), FAIL)?;
    } else if p.key == SYMBOLS {
        ensure(HELPER.iter().any(|(name, _)| *name == root.0), FAIL)?;
    } else {
        ensure(key_ok(&p.key) && allowed(&root.0, p.key == CSP), FAIL)?;
    }
    let active = game.join(&root.0);
    let disabled = game.join(".cm-addons").join(&p.key).join(&root.0);
    let found = active.try_exists().map_err(|_| FAIL)?;
    ensure(found != disabled.try_exists().map_err(|_| FAIL)?, FAIL)?;
    let path = if found { active } else { disabled };
    direct(&path)?;
    let m = path.metadata().map_err(|_| FAIL)?;
    ensure((m.dev(), m.ino()) == (root.1, root.2), FAIL)?;
    Ok(found)
}
fn toggle(game: &Path, p: &Package, enable: bool) -> Result<()> {
    let mut moves = vec![];
    for root in &p.roots {
        if location(game, p, root)? == enable {
            continue;
        }
        let a = game.join(&root.0);
        let b = game.join(".cm-addons").join(&p.key).join(&root.0);
        if enable && p.key == SYMBOLS {
            let (_, hash) = HELPER
                .iter()
                .find(|(name, _)| *name == root.0)
                .ok_or(FAIL)?;
            verified(&b, hash)?;
        }
        moves.push(if enable { (b, a) } else { (a, b) });
    }
    if enable {
        moves.reverse()
    }
    for (i, (from, to)) in moves.iter().enumerate() {
        if let Err(e) = move_new(from, to) {
            for (a, b) in moves[..i].iter().rev() {
                let _ = move_new(b, a);
            }
            return Err(e);
        }
    }
    Ok(())
}
fn record(state: &Path, key: &str) -> Result<Package> {
    ensure(key_ok(key), FAIL)?;
    let p: Package = serde_json::from_slice(&store::read(&state.join(format!("{key}.json")))?.1)
        .map_err(|_| FAIL)?;
    ensure(p.key == key && !p.roots.is_empty(), FAIL)?;
    Ok(p)
}
const STOCK_MAPPING: &str = "021015512f63540df1244470b9cf3191bf54b5b78a1b9d1eaf424f14878eb675";
const WINE_MAPPING: &str = "8a07997da221e8e55d189fa0462e1a2db40063de471d8b8abc4ab4a1a99f26eb";

fn mapping(game: &Path, state: &Path, change: Option<bool>) -> Result<&'static str> {
    ensure(build(game) == 3465, FAIL)?;
    let target = game.join("extension/config/data_alt_mapping.ini");
    let store = Store::open(state.join("wine-mapping"), target)?;
    store.acquire()?;
    let (stamp, bytes) = store.snapshot()?;
    if let Some(mut r) = store.record()?.filter(|r| r.phase != "restored") {
        let applied = store.check(&r)?;
        if let Some(restore) = change {
            ensure(restore, FAIL)?;
            store.finish(&mut r, true)?;
            return Ok("stock");
        }
        return Ok(if applied { "patched" } else { "pending" });
    }
    ensure(store::hash(&bytes) == STOCK_MAPPING, FAIL)?;
    if let Some(restore) = change {
        ensure(
            !game
                .join("acs_publics.txt")
                .try_exists()
                .map_err(|_| FAIL)?,
            "Disable the CSP symbol helper before changing Wine mappings.",
        )?;
        ensure(!restore, FAIL)?;
        // Only this exact release ends with the Wine-specific symbol overrides.
        let (prefix, _) = std::str::from_utf8(&bytes)
            .map_err(|_| FAIL)?
            .split_once("[NAMES_WINE]")
            .ok_or(FAIL)?;
        ensure(store::hash(prefix.as_bytes()) == WINE_MAPPING, FAIL)?;
        let mut r = store.apply(stamp, prefix.as_bytes(), "CSP 0.2.11 Wine mapping".into())?;
        store.finish(&mut r, false)?;
        return Ok("patched");
    }
    Ok("stock")
}

// CSP logs can contain private session details. Return only a fixed diagnostic.
pub(super) fn startup_status(
    target: &Path,
    game: &Path,
    session: Option<(&str, std::time::SystemTime)>,
) -> Option<&'static str> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = target
        .parent()?
        .parent()?
        .join("logs/custom_shaders_patch.log");
    direct(&path).ok()?;
    let mut f = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    if let Some((key, end)) = session {
        let modified = meta.modified().ok()?;
        if modified > end
            || modified
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos()
                < key.parse::<u128>().ok()?
        {
            return None;
        }
    }
    let mapping = game.join("extension/config/data_alt_mapping.ini");
    direct(&mapping).ok()?;
    if mapping.metadata().ok()?.modified().ok()? > meta.modified().ok()? {
        return Some("outdated");
    }
    f.seek(std::io::SeekFrom::Start(meta.len().saturating_sub(8192)))
        .ok()?;
    let mut tail = Vec::new();
    f.take(8192).read_to_end(&mut tail).ok()?;
    let text = String::from_utf8_lossy(&tail);
    let (_, last) = text.rsplit_once("CSP v0.2.11 b3465, enabled")?;
    (last.contains("Running with Wine") && last.contains("Failed to initialize"))
        .then_some("failed")
}
pub(super) fn run(request: Operation, game: &Path, guard: &Store) -> Result<Value> {
    guard.acquire()?;
    let state = guard.directory().join("addons");
    fs::create_dir_all(&state).map_err(|_| FAIL)?;
    direct(&state)?;
    if matches!(request, Operation::List) {
        let mut names = vec![];
        let mut packages = vec![];
        if let Ok(files) = fs::read_dir(downloads()?) {
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if supported(&name) && f.file_type().is_ok_and(|t| t.is_file()) {
                    names.push(name)
                }
            }
        }
        names.sort();
        for entry in fs::read_dir(&state).map_err(|_| FAIL)?.flatten() {
            let file = entry.file_name();
            let Some(key) = file.to_str().and_then(|f| f.strip_suffix(".json")) else {
                continue;
            };
            let p = record(&state, key)?;
            let flags = p
                .roots
                .iter()
                .map(|r| location(game, &p, r))
                .collect::<Result<Vec<_>>>();
            let enabled = flags.as_ref().is_ok_and(|f| f.iter().all(|b| *b));
            let partial = flags
                .as_ref()
                .is_ok_and(|f| !enabled && f.iter().any(|b| *b));
            packages.push(json!({"title":p.title,"penalty":key==penalty::HASH,"active":key==penalty::HASH && penalty_active(game,guard),"key":key,"enabled":enabled,"conflict":flags.is_err(),"partial":partial}));
        }
        return Ok(
            json!({"archives":names,"packages":packages,"build":build(game),"writable":closed()?,"mapping":if game.join("acs_publics.txt").exists(){None}else{mapping(game,&state,None).ok()},"startup":startup_status(&guard.target,game,None)}),
        );
    }
    let write = !matches!(request, Operation::Inspect { .. });
    if write {
        ensure(
            closed()?
                && guard
                    .record()?
                    .is_none_or(|r| matches!(r.phase.as_str(), "restored" | "kept")),
            "Close Assetto Corsa and its launcher and resolve any pending session first.",
        )?;
    }
    let (name, expected) = match request {
        Operation::WineMapping { restore } => {
            mapping(game, &state, Some(restore))?;
            return Ok(Value::Null);
        }
        Operation::Toggle { key, enabled } => {
            penalty::apply(game, guard, &record(&state, &key)?, enabled)?;
            return Ok(Value::Null);
        }
        Operation::Inspect { name } => (name, None),
        Operation::Install { name, digest } => (name, Some(digest)),
        _ => return Err(BAD.into()),
    };
    let dropped = if name.starts_with("drop/") {
        Some(crate::drops::resolve(&name)?)
    } else {
        None
    };
    let title_name = if let Some(path) = &dropped {
        path.file_name()
            .and_then(|n| n.to_str())
            .ok_or(BAD)?
            .to_owned()
    } else {
        name.clone()
    };
    let mut file = if name != "official-csp" {
        let path = match dropped {
            Some(path) => path,
            None => local(&name)?,
        };
        use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
        direct(&path)?;
        ensure(path.is_file() && supported(&title_name), BAD)?;
        let input = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
            .map_err(|_| BAD)?;
        let meta = input.metadata().map_err(|_| BAD)?;
        ensure(
            meta.is_file()
                && meta.len() <= 4_294_967_296
                && fs::read_link(format!("/proc/self/fd/{}", input.as_raw_fd()))
                    .map_err(|_| BAD)?
                    == path,
            BAD,
        )?;
        // Install from an immutable snapshot so edits during extraction cannot change the reviewed package.
        if write {
            let tmp = state.join(format!(".drop-{}", std::process::id()));
            let mut snapshot = File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)
                .map_err(|_| FAIL)?;
            fs::remove_file(tmp).map_err(|_| FAIL)?;
            ensure(
                std::io::copy(&mut input.take(meta.len() + 1), &mut snapshot).map_err(|_| FAIL)?
                    == meta.len(),
                FAIL,
            )?;
            snapshot.rewind().map_err(|_| FAIL)?;
            snapshot
        } else {
            input
        }
    } else {
        let cached = state.join("csp-0.2.11.zip");
        if !cached.try_exists().map_err(|_| DOWNLOAD)? {
            let tmp = state.join(format!("download-{}", std::process::id()));
            let result = Command::new("/usr/bin/curl")
                .args([
                    "-q",
                    "-fsSL",
                    "--proto",
                    "=https",
                    "--max-time",
                    "150",
                    "--max-filesize",
                    "190000000",
                    "--output",
                    "-",
                    "https://acstuff.club/patch/?get=0.2.11",
                ])
                .stdout(File::create_new(&tmp).map_err(|_| DOWNLOAD)?)
                .stderr(std::process::Stdio::null())
                .status();
            if !result.is_ok_and(|r| r.success())
                || digest(&mut File::open(&tmp).map_err(|_| DOWNLOAD)?)? != CSP
            {
                let _ = fs::remove_file(tmp);
                return Err(DOWNLOAD.into());
            }
            move_new(&tmp, &cached)?;
        }
        direct(&cached)?;
        File::open(cached).map_err(|_| DOWNLOAD)?
    };
    let hash = digest(&mut file)?;
    ensure(name != "official-csp" || hash == CSP, DOWNLOAD)?;
    if let Some(key) = &expected {
        ensure(
            key == &hash && key_ok(key),
            "The archive changed since inspection. Drop or inspect it again.",
        )?;
    }
    if title_name.to_ascii_lowercase().ends_with(".7z") {
        file = seven_zip(file, &state)?;
    }
    let rp = hash == penalty::HASH;
    // Parse the executable add-on from an immutable, hash-checked snapshot.
    trait ArchiveSource: Read + Seek {}
    impl<T: Read + Seek> ArchiveSource for T {}
    let source: Box<dyn ArchiveSource> = if rp {
        let mut bytes = Vec::new();
        file.take(1_637_135)
            .read_to_end(&mut bytes)
            .map_err(|_| BAD)?;
        ensure(store::hash(&bytes) == penalty::HASH, BAD)?;
        Box::new(std::io::Cursor::new(bytes))
    } else {
        Box::new(file)
    };
    let mut archive = ZipArchive::new(source).map_err(|_| BAD)?;
    let (roots, size, skipped) = if rp {
        let (roots, size) = penalty::plan(&mut archive)?;
        (roots, size, BTreeSet::new())
    } else {
        plan(&mut archive, &hash)?
    };
    let title = if rp {
        "Real Penalty 1.05.01".to_owned()
    } else if hash == CSP {
        "Custom Shaders Patch 0.2.11".to_string()
    } else {
        title_name
    };
    ensure(
        !state
            .join(format!("{hash}.json"))
            .try_exists()
            .map_err(|_| FAIL)?,
        "This package is already managed. Check Mods to enable it.",
    )?;
    for root in &roots {
        ensure(!game.join(root).try_exists().map_err(|_| FAIL)?, FAIL)?
    }
    let Some(key) = expected else {
        return Ok(
            json!({"title":title,"digest":hash,"roots":roots,"size":size,"files":archive.len()-skipped.len(),"skipped":skipped,"csp":hash==CSP,"penalty":rp,"supra":hash==SUPRA}),
        );
    };
    ensure(key == hash && key_ok(&key), FAIL)?;
    let holding = game.join(".cm-addons");
    fs::create_dir_all(&holding).map_err(|_| FAIL)?;
    direct(&holding)?;
    let dir = holding.join(&key);
    ensure(!dir.try_exists().map_err(|_| FAIL)?, FAIL)?;
    if let Err(e) = extract(&mut archive, &dir, &skipped) {
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    let mut package = Package {
        title,
        key,
        roots: vec![],
    };
    for root in roots {
        let m = dir.join(&root).metadata().map_err(|_| FAIL)?;
        package.roots.push((root, m.dev(), m.ino()));
    }
    store::write_new(
        &state.join(format!("{hash}.json")),
        &serde_json::to_vec(&package).map_err(|_| FAIL)?,
        0o600,
    )?;
    ensure(closed()?, "Close the game before enabling this package.")?;
    penalty::apply(game, guard, &package, true)?;
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bare_cars_need_metadata_physics_and_a_model_and_cannot_smuggle_scripts() {
        use std::io::{Cursor, Write};
        let make = |extra: &str| {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in ["example/ui/ui_car.json", "example/data.acd", extra] {
                zip.start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(b"fixture").unwrap();
            }
            ZipArchive::new(zip.finish().unwrap()).unwrap()
        };
        let mut car = make("example/car.kn5");
        assert_eq!(plan(&mut car, "").unwrap().0, ["content/cars/example"]);
        assert!(plan(&mut make("example/collider.kn5"), "").is_err());
        assert!(plan(&mut make("other/car.kn5"), "").is_err());
        for suffix in ["lua", "zip"] {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in [
                format!("{SUPRA_ROOT}/car.kn5"),
                format!("{SUPRA_ROOT}/extension/display.{suffix}"),
            ] {
                zip.start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
            }
            let mut archive = ZipArchive::new(zip.finish().unwrap()).unwrap();
            assert!(plan(&mut archive, "different").is_err());
        }
    }
    #[test]
    fn dropped_zip_requires_reviewed_bytes_and_installs_only_into_fixture() {
        use std::io::Write;
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("cm-drop-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let game = root.join("game");
        fs::create_dir_all(game.join("content/tracks")).unwrap();
        let zip = root.join("Test circuit.zip");
        let write = |payload: &[u8]| {
            let mut writer = zip::ZipWriter::new(File::create(&zip).unwrap());
            writer
                .start_file(
                    "Circuit/content/tracks/sample/track.kn5",
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
            writer.write_all(payload).unwrap();
            writer.finish().unwrap();
        };
        write(b"initial");
        let name = crate::drops::register(std::slice::from_ref(&zip))[0]
            .0
            .clone();
        let call = |op| {
            run(
                op,
                &game,
                &Store::open(root.join("state"), root.join("race.ini")).unwrap(),
            )
        };
        let inspect = || call(Operation::Inspect { name: name.clone() });
        let review = inspect().unwrap();
        assert_eq!(review["roots"], json!(["content/tracks/sample"]));
        let target = game.join("content/tracks/sample/track.kn5");
        assert!(!target.exists());
        if closed().unwrap() {
            let install = |plan: &Value| {
                call(Operation::Install {
                    name: name.clone(),
                    digest: plan["digest"].as_str().unwrap().into(),
                })
            };
            write(b"replacement");
            assert!(install(&review).is_err());
            assert!(!target.exists());
            install(&inspect().unwrap()).unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"replacement");
            assert!(inspect().is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn diagnose_only_the_latest_csp_session() {
        let dir = std::env::temp_dir().join(format!("cm-log-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("logs")).unwrap();
        let log = dir.join("logs/custom_shaders_patch.log");
        let target = dir.join("cfg/race.ini");
        let header = "CSP v0.2.11 b3465, enabled";
        let failed = format!("{header}\nRunning with Wine\nFailed to initialize");
        fs::write(&log, format!("{}{failed}", " ".repeat(1048576))).unwrap();
        fs::create_dir_all(dir.join("extension/config")).unwrap();
        let mapping = File::create(dir.join("extension/config/data_alt_mapping.ini")).unwrap();
        let logged = log.metadata().unwrap().modified().unwrap();
        let delta = std::time::Duration::from_secs(10);
        mapping.set_modified(logged + delta).unwrap();
        assert_eq!(startup_status(&target, &dir, None), Some("outdated"));
        mapping.set_modified(logged - delta).unwrap();
        assert_eq!(startup_status(&target, &dir, None), Some("failed"));
        let key = logged
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        assert_eq!(
            startup_status(&target, &dir, Some((&key.to_string(), logged))),
            Some("failed")
        );
        assert_eq!(
            startup_status(
                &target,
                &dir,
                Some((&(key + 1).to_string(), logged + delta))
            ),
            None
        );
        assert_eq!(
            startup_status(&target, &dir, Some(("0", logged - delta))),
            None
        );
        fs::write(log, format!("{failed}\n{header}\nRunning with Wine")).unwrap();
        assert_eq!(startup_status(&target, &dir, None), None);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn helper_does_not_expand_zip_permissions_or_load_partial_files() {
        for (name, _) in HELPER {
            assert!(!allowed(name, false));
            assert!(!allowed(name, true));
        }
        let dir = std::env::temp_dir().join(format!("cm-symbols-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        assert!(!symbols_active(&dir, &dir).unwrap());
        fs::write(dir.join("acs_publics.txt"), "invalid").unwrap();
        assert!(symbols_active(&dir, &dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    #[ignore = "requires bsdtar with 7z support"]
    fn lfm_7z_wrapper_and_disallowed_script() {
        let dir = std::env::temp_dir().join(format!("cm-archive-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let root = dir.join("series/content/tracks/circuit");
        fs::create_dir_all(root.join("lfm_standing/data")).unwrap();
        fs::write(root.join("circuit.kn5"), b"model").unwrap();
        fs::write(root.join("lfm_standing/data/semaphore.bak"), b"backup").unwrap();
        let convert = || {
            assert!(Command::new("/usr/bin/bsdtar")
                .current_dir(&dir)
                .args(["-cf", "test.7z", "--format", "7zip", "series"])
                .status()
                .unwrap()
                .success());
            let converted = seven_zip(File::open(dir.join("test.7z")).unwrap(), &dir).unwrap();
            ZipArchive::new(converted).unwrap()
        };
        fs::create_dir_all(root.join("full_lfm/ai")).unwrap();
        fs::write(root.join("notes.pdf"), b"doc").unwrap();
        fs::write(root.join("full_lfm/ai/fast_lane.ai BY AUTHOR"), b"alt").unwrap();
        assert!(plan(&mut convert(), "").is_err());
        fs::write(root.join("full_lfm/ai/fast_lane.ai"), b"active").unwrap();
        let mut archive = convert();
        let (roots, size, skipped) = plan(&mut archive, "").unwrap();
        assert_eq!(roots, ["content/tracks/circuit"]);
        assert_eq!(skipped.len(), 2);
        assert_eq!(size, 17);
        extract(&mut archive, &dir.join("output"), &skipped).unwrap();
        let installed = dir.join("output/content/tracks/circuit");
        assert!(!installed.join("notes.pdf").exists());
        assert!(!installed
            .join("full_lfm/ai/fast_lane.ai BY AUTHOR")
            .exists());
        assert_eq!(
            fs::read(installed.join("full_lfm/ai/fast_lane.ai")).unwrap(),
            b"active"
        );
        assert_eq!(
            fs::read(dir.join("output/content/tracks/circuit/circuit.kn5")).unwrap(),
            b"model"
        );
        fs::write(root.join("script.lua"), b"blocked").unwrap();
        assert!(plan(&mut convert(), "").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn package_scope() {
        for name in [
            "content/tracks/..",
            "extension",
            "apps/python/example",
            "content/cars/a/../b",
            "dwrite.dll",
        ] {
            assert!(!allowed(name, false));
        }
        assert!(allowed("content/cars/gt-a", false));
    }
    #[test]
    fn round_trip_in_disposable_game() {
        let tmp = std::env::temp_dir().join(format!("cm-mod-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let root = "content/tracks/test";
        let key = "a".repeat(64);
        let dir = tmp.join(".cm-addons").join(&key).join(root);
        fs::create_dir_all(&dir).unwrap();
        let m = dir.metadata().unwrap();
        let p = Package {
            title: "fixture".into(),
            key,
            roots: vec![(root.into(), m.dev(), m.ino())],
        };
        toggle(&tmp, &p, true).unwrap();
        assert!(tmp.join(root).exists());
        toggle(&tmp, &p, false).unwrap();
        assert!(dir.exists());
        fs::create_dir(tmp.join(root)).unwrap();
        assert!(toggle(&tmp, &p, true).is_err());
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    #[ignore = "requires an explicitly supplied official archive"]
    fn official_archive() {
        let mut file = File::open(std::env::var_os("CM_CSP_TEST_ZIP").unwrap()).unwrap();
        assert_eq!(digest(&mut file).unwrap(), CSP);
        let mut zip = ZipArchive::new(file).unwrap();
        let (roots, _, skipped) = plan(&mut zip, CSP).unwrap();
        assert_eq!(roots, ["dwrite.dll", "extension"]);
        let path = std::env::temp_dir().join(format!("cm-zip-{}", std::process::id()));
        extract(&mut zip, &path, &skipped).unwrap();
        assert_eq!(build(&path), 3465);
        let file = path.join("extension/config/data_alt_mapping.ini");
        let original = fs::read(&file).unwrap();
        assert_eq!(mapping(&path, &path, None).unwrap(), "stock");
        assert_eq!(mapping(&path, &path, Some(false)).unwrap(), "patched");
        assert!(mapping(&path, &path, Some(false)).is_err());
        assert_eq!(mapping(&path, &path, None).unwrap(), "patched");
        mapping(&path, &path, Some(true)).unwrap();
        assert_eq!(fs::read(&file).unwrap(), original);
        fs::write(&file, "custom").unwrap();
        assert!(mapping(&path, &path, Some(false)).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"custom");
        for name in [
            "weather_fx",
            "lighting_fx",
            "grass_fx",
            "extra_fx",
            "graphics_adjustments",
        ] {
            let bytes = fs::read(path.join(format!("extension/config/{name}.ini"))).unwrap();
            let values =
                super::super::settings::edit(&bytes, &["BASIC.ENABLED"], &Default::default())
                    .unwrap()
                    .0;
            assert!(values.contains_key("BASIC.ENABLED"));
        }
        fs::remove_dir_all(path).unwrap();
    }
}
