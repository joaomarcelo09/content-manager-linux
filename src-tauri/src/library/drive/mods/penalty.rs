use super::super::settings::edit;
use super::*;
use std::collections::BTreeMap;

// Only the explicitly reviewed archive can install native Python modules.
pub(super) const HASH: &str = "b4c5d76f4e8467c2e1aa9774e55175c67c0c6122bf5004f21e7c862467da1a8a";
const APP: &str = "apps/python/RealPenalty";
const FIELD: &str = "REALPENALTY.ACTIVE";
pub(super) fn allowed(path: &str) -> bool {
    path == APP
        || path
            .strip_prefix("content/gui/icons/Real Penalty - ")
            .is_some_and(|name| name.ends_with(".png") && !name.contains(['/', '\\', ':']))
}

pub(super) fn plan(archive: &mut ZipArchive<impl Read + Seek>) -> Result<(Vec<String>, u64)> {
    let mut roots = BTreeSet::new();
    let mut size = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| BAD)?;
        let path = entry.name();
        ensure(entry.enclosed_name().is_some() && !entry.is_symlink(), BAD)?;
        if entry.is_dir() || path == "readme.txt" {
            continue;
        }
        let root = if path.starts_with("apps/python/RealPenalty/") {
            APP
        } else {
            path
        };
        ensure(allowed(root), BAD)?;
        roots.insert(root.to_owned());
        size += entry.size();
    }
    ensure(roots.len() == 23 && roots.contains(APP), BAD)?;
    Ok((roots.into_iter().collect(), size))
}

fn enabled(bytes: &[u8]) -> Result<Option<bool>> {
    let (fields, _) = edit(bytes, &[FIELD], &BTreeMap::new())?;
    match fields.get(FIELD).map(String::as_str) {
        Some("1") => Ok(Some(true)),
        Some("0") => Ok(Some(false)),
        None => Ok(None),
        _ => Err(FAIL.into()),
    }
}
fn update(bytes: &[u8], enable: bool) -> Result<Vec<u8>> {
    if enabled(bytes)?.is_some() {
        return Ok(edit(
            bytes,
            &[FIELD],
            &BTreeMap::from([(FIELD.into(), if enable { "1" } else { "0" }.into())]),
        )?
        .1);
    }
    if !enable {
        return Ok(bytes.to_vec());
    }
    let nl = if bytes.windows(2).any(|w| w == b"\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = bytes.to_vec();
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.extend(nl.as_bytes())
    }
    out.extend(format!("{nl}[REALPENALTY]{nl}ACTIVE=1{nl}").as_bytes());
    ensure(enabled(&out)? == Some(true), FAIL)?;
    Ok(out)
}
pub(in super::super) fn active(game: &Path, guard: &Store) -> bool {
    game.join(APP).join("RealPenalty.py").is_file()
        && game.join(APP).join("utilities/Lib64/wrapper.pyd").is_file()
        && store::read(&guard.target.with_file_name("python.ini"))
            .is_ok_and(|(_, b)| enabled(&b) == Ok(Some(true)))
}
pub(super) fn apply(game: &Path, guard: &Store, p: &Package, enable: bool) -> Result<()> {
    if p.key != HASH {
        return toggle(game, p, enable);
    }
    let config = Store::open(
        guard.directory().join("real-penalty"),
        guard.target.with_file_name("python.ini"),
    )?;
    config.acquire()?;
    let (stamp, prior) = config.snapshot()?;
    let next = update(&prior, enable)?;
    ensure(closed()?, store::BUSY)?;
    toggle(game, p, enable)?;
    if prior != next {
        let mut r = match config.apply(stamp, &next, "Real Penalty · python.ini".into()) {
            Ok(r) => r,
            Err(e) => {
                toggle(game, p, !enable)?;
                return Err(e);
            }
        };
        config.finish(&mut r, false)?;
    }
    ensure(!enable || active(game, guard), FAIL)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_preserves_other_apps_and_refuses_duplicates() {
        let prior = b"[CHAT]\r\nACTIVE=1\r\n";
        let on = update(prior, true).unwrap();
        assert_eq!(
            on,
            b"[CHAT]\r\nACTIVE=1\r\n\r\n[REALPENALTY]\r\nACTIVE=1\r\n"
        );
        assert_eq!(update(&on, true).unwrap(), on);
        let off = update(&on, false).unwrap();
        assert!(off.starts_with(prior));
        assert_eq!(enabled(&off).unwrap(), Some(false));
        assert!(update(b"[RealPenalty]\nACTIVE=1\n[REALPENALTY]\nACTIVE=0", true).is_err());
        assert!(!allowed("content/gui/icons/Real Penalty - x/../../bad.png"));
        assert!(!super::super::allowed(APP, false));
    }
}
