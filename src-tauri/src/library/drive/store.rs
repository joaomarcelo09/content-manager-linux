use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, String>;
const CONFLICT:&str="Configuration changed or redirected. No overwrite allowed. Keep your backup and review the affected settings file.";
const BROKEN: &str =
    "Practice backup missing or damaged. Check the private practice directory before continuing.";
pub const BUSY: &str = "Another Practice operation is active. Wait for the simulator to exit.";
trait Disk<T> {
    fn disk(self) -> Result<T>;
}
impl<T> Disk<T> for io::Result<T> {
    fn disk(self) -> Result<T> {
        self.map_err(|_| {
            "Cannot access configuration files. Check permissions and free space.".into()
        })
    }
}
pub fn ensure(value: bool, msg: &str) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(msg.into())
    }
}
pub fn direct(path: &Path) -> Result<()> {
    ensure(
        path.is_absolute() && path.canonicalize().disk()? == path,
        CONFLICT,
    )
}
fn id(p: &Path) -> Result<[u64; 2]> {
    direct(p)?;
    let m = p.metadata().disk()?;
    Ok([m.dev(), m.ino()])
}
pub(super) fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct Stamp {
    dir: [u64; 2],
    file: [u64; 2],
    mode: u32,
    modified: (i64, i64),
    digest: String,
}
pub(super) fn read(path: &Path) -> Result<(Stamp, Vec<u8>)> {
    let parent = path.parent().ok_or(CONFLICT)?;
    let dir = id(parent)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .disk()?;
    let m = file.metadata().disk()?;
    // Reject ACLs and other extended metadata that a replacement would drop.
    use std::os::fd::AsRawFd;
    // SAFETY: valid file descriptor, null buffer with length zero only queries size.
    let attrs = unsafe { libc::flistxattr(file.as_raw_fd(), std::ptr::null_mut(), 0) };
    ensure(
        m.is_file()
            && m.nlink() == 1
            && m.uid() == effective_uid()
            && m.gid() == effective_gid()
            && m.mode() & 0o7022 == 0
            && attrs == 0,
        CONFLICT,
    )?;
    let mut bytes = Vec::new();
    (&file).take(1048577).read_to_end(&mut bytes).disk()?;
    let after = file.metadata().disk()?;
    ensure(
        bytes.len() <= 1048576
            && m.ctime() == after.ctime()
            && m.ctime_nsec() == after.ctime_nsec()
            && id(path)? == [m.dev(), m.ino()]
            && dir == id(parent)?,
        CONFLICT,
    )?;
    Ok((
        Stamp {
            dir,
            file: [m.dev(), m.ino()],
            mode: m.mode() & 0o777,
            modified: (m.mtime(), m.mtime_nsec()),
            digest: hash(&bytes),
        },
        bytes,
    ))
}
fn effective_uid() -> u32 {
    unsafe { libc::geteuid() }
}
fn effective_gid() -> u32 {
    unsafe { libc::getegid() }
}
pub(super) fn write_new(p: &Path, data: &[u8], mode: u32) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(p)
        .disk()?;
    f.write_all(data).disk()?;
    f.set_permissions(fs::Permissions::from_mode(mode)).disk()?;
    f.sync_all().disk()
}
fn publish(tmp: &Path, to: &Path) -> Result<()> {
    fs::rename(tmp, to).disk()?;
    File::open(to.parent().ok_or(CONFLICT)?)
        .disk()?
        .sync_all()
        .disk()
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Record {
    pub key: String,
    pub original: Stamp,
    pub applied: Stamp,
    pub phase: String,
    pub label: String,
    pub restore: Option<Stamp>,
    #[serde(default)]
    pub online: bool,
}
pub struct Store {
    pub target: PathBuf,
    dir: PathBuf,
    pub lock: File,
}
impl Store {
    pub fn directory(&self) -> &Path {
        &self.dir
    }
    pub fn open(dir: PathBuf, target: PathBuf) -> Result<Self> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .disk()?;
        direct(&dir)?;
        let m = dir.metadata().disk()?;
        ensure(
            m.uid() == effective_uid() && m.mode() & 0o077 == 0,
            CONFLICT,
        )?;
        let lock = File::open(&dir).disk()?;
        Ok(Self { dir, target, lock })
    }
    pub fn acquire(&self) -> Result<()> {
        self.lock.try_lock().map_err(|_| BUSY.into())
    }
    pub fn snapshot(&self) -> Result<(Stamp, Vec<u8>)> {
        read(&self.target)
    }
    pub fn token(&self, stamp: &Stamp, selection: &impl Serialize) -> Result<String> {
        Ok(hash(
            &serde_json::to_vec(&(stamp, selection, &self.target)).map_err(|_| CONFLICT)?,
        ))
    }
    fn journal(&self) -> PathBuf {
        self.dir.join("current.json")
    }
    pub fn record(&self) -> Result<Option<Record>> {
        let p = self.journal();
        if !p.try_exists().disk()? {
            return Ok(None);
        }
        let r: Record = serde_json::from_slice(&read(&p)?.1).map_err(|_| BROKEN)?;
        ensure(
            r.key.len() == 32 && r.key.bytes().all(|v| v.is_ascii_digit()),
            BROKEN,
        )?;
        Ok(Some(r))
    }
    pub fn save(&self, r: &Record) -> Result<()> {
        let temp = self.dir.join(format!(".journal-{}", unique()?));
        write_new(&temp, &serde_json::to_vec(r).map_err(|_| BROKEN)?, 0o600)?;
        publish(&temp, &self.journal())
    }
    fn backup(&self, r: &Record) -> Result<Vec<u8>> {
        let b = read(&self.dir.join(format!("{}.bak", r.key)))
            .map_err(|_| BROKEN)?
            .1;
        ensure(hash(&b) == r.original.digest, BROKEN)?;
        Ok(b)
    }
    pub fn check(&self, r: &Record) -> Result<bool> {
        self.backup(r)?;
        let now = self.snapshot()?.0;
        if now == r.original || Some(&now) == r.restore.as_ref() {
            return Ok(false);
        }
        ensure(now == r.applied, CONFLICT)?;
        Ok(true)
    }
    fn stage(&self, data: &[u8], expected: &Stamp) -> Result<(PathBuf, Stamp)> {
        self.stage_mode(data, expected, expected.mode)
    }
    fn stage_mode(&self, data: &[u8], expected: &Stamp, mode: u32) -> Result<(PathBuf, Stamp)> {
        let tmp = self.target.with_file_name(format!(".cm-{}", unique()?));
        ensure(id(tmp.parent().ok_or(CONFLICT)?)? == expected.dir, CONFLICT)?;
        write_new(&tmp, data, mode)?;
        let (stamp, bytes) = read(&tmp)?;
        ensure(
            bytes == data && stamp.dir == expected.dir && stamp.mode == mode,
            CONFLICT,
        )?;
        Ok((tmp, stamp))
    }
    fn commit(&self, tmp: &Path, before: &Stamp, after: &Stamp) -> Result<()> {
        ensure(
            read(tmp)?.0 == *after && self.snapshot()?.0 == *before,
            CONFLICT,
        )?;
        publish(tmp, &self.target)?;
        ensure(self.snapshot()?.0 == *after, CONFLICT)
    }
    pub fn apply(&self, original: Stamp, data: &[u8], label: String) -> Result<Record> {
        self.prepare(original, data, label, false)
    }
    pub fn apply_private(&self, original: Stamp, data: &[u8], label: String) -> Result<Record> {
        self.prepare(original, data, label, true)
    }
    fn prepare(&self, original: Stamp, data: &[u8], label: String, online: bool) -> Result<Record> {
        if let Some(r) = self.record()? {
            ensure(
                matches!(r.phase.as_str(), "kept" | "restored"),
                "Resolve the previous Practice first.",
            )?;
        }
        let (stamp, b) = self.snapshot()?;
        ensure(stamp == original, CONFLICT)?;
        let key = unique()?;
        let backup = self.dir.join(format!("{key}.bak"));
        write_new(&backup, &b, 0o600)?;
        File::open(&self.dir).disk()?.sync_all().disk()?;
        ensure(read(&backup)?.1 == b, BROKEN)?;
        let (tmp, applied) = if online {
            self.stage_mode(data, &original, 0o600)?
        } else {
            self.stage(data, &original)?
        };
        let r = Record {
            key,
            original,
            applied,
            phase: "prepared".into(),
            label,
            restore: None,
            online,
        };
        self.save(&r)?;
        self.commit(&tmp, &r.original, &r.applied)?;
        Ok(r)
    }
    // Explicit recovery only for a modified, still-private online file at the same inode.
    pub fn conflict_review(&self, r: &Record) -> Result<(Stamp, String)> {
        ensure(
            r.online && matches!(r.phase.as_str(), "exited" | "failed") && r.restore.is_none(),
            CONFLICT,
        )?;
        self.backup(r)?;
        let (stamp, _) = self.snapshot()?;
        ensure(
            stamp != r.applied
                && stamp.dir == r.applied.dir
                && stamp.file == r.applied.file
                && stamp.mode == 0o600,
            CONFLICT,
        )?;
        let token = self.token(&stamp, &r.key)?;
        Ok((stamp, token))
    }
    pub fn recover_online(&self, token: &str) -> Result<()> {
        let mut r = self.record()?.ok_or(CONFLICT)?;
        let (stamp, expected) = self.conflict_review(&r)?;
        ensure(token == expected, CONFLICT)?;
        r.applied = stamp;
        self.finish(&mut r, true)
    }
    pub fn finish(&self, r: &mut Record, restore: bool) -> Result<()> {
        if self.check(r)? {
            if restore {
                let data = self.backup(r)?;
                let (tmp, after) = self.stage_mode(&data, &r.applied, r.original.mode)?;
                r.restore = Some(after.clone());
                self.save(r)?;
                self.commit(&tmp, &r.applied, &after)?;
            }
        } else {
            ensure(restore, "No applied session to keep.")?
        }
        r.phase = if restore { "restored" } else { "kept" }.into();
        self.save(r)?;
        let mut backups = fs::read_dir(&self.dir)
            .disk()?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                n.len() == 36
                    && n.ends_with(".bak")
                    && n.bytes().take(32).all(|b| b.is_ascii_digit())
            })
            .collect::<Vec<_>>();
        backups.sort();
        backups.reverse();
        for old in backups.into_iter().skip(5) {
            if old != format!("{}.bak", r.key) {
                fs::remove_file(self.dir.join(old)).disk()?;
            }
        }
        Ok(())
    }
}
fn unique() -> Result<String> {
    Ok(format!(
        "{:032}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| CONFLICT)?
            .as_nanos()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(test: impl FnOnce(Store)) {
        let root = std::env::temp_dir().join(format!("cm-test-{}", unique().unwrap()));
        fs::create_dir(&root).unwrap();
        let target = root.join("race.ini");
        write_new(&target, b"prior", 0o640).unwrap();
        let store = Store::open(root.join("state"), target).unwrap();
        test(store);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn online_secrets_are_private_and_never_in_the_journal() {
        fixture(|s| {
            let original = s.snapshot().unwrap().0;
            let mut r = s
                .apply_private(original, b"PASSWORD=temporary-secret", "Online".into())
                .unwrap();
            assert_eq!(s.snapshot().unwrap().0.mode, 0o600);
            assert!(!fs::read_to_string(s.journal())
                .unwrap()
                .contains("temporary-secret"));
            s.finish(&mut r, true).unwrap();
            let (stamp, bytes) = s.snapshot().unwrap();
            assert_eq!(stamp.mode, 0o640);
            assert_eq!(bytes, b"prior");
        })
    }
    #[test]
    fn conflict_review_expires_after_another_write() {
        fixture(|s| {
            let mut r = s
                .apply_private(s.snapshot().unwrap().0, b"private", "Online".into())
                .unwrap();
            fs::write(&s.target, b"modified").unwrap();
            assert!(s.conflict_review(&r).is_err());
            r.phase = "exited".into();
            s.save(&r).unwrap();
            let (_, token) = s.conflict_review(&r).unwrap();
            fs::write(&s.target, b"modified again").unwrap();
            assert!(s.recover_online(&token).is_err());
            assert!(s.finish(&mut r, true).is_err());
            s.recover_online(&s.conflict_review(&r).unwrap().1).unwrap();
            assert_eq!(s.snapshot().unwrap().1, b"prior");
        })
    }
    #[test]
    fn interrupted_apply_restore_and_lock() {
        fixture(|s| {
            s.acquire().unwrap();
            let second = Store::open(s.dir.clone(), s.target.clone()).unwrap();
            assert!(second.acquire().is_err());
            s.apply(s.snapshot().unwrap().0, b"selected", "A".into())
                .unwrap();
            drop(s);
            second.acquire().unwrap();
            let mut r = second.record().unwrap().unwrap();
            second.finish(&mut r, true).unwrap();
            let (stamp, b) = second.snapshot().unwrap();
            assert_eq!(b, b"prior");
            assert_eq!(stamp.mode, 0o640);
        })
    }
    #[test]
    fn refuses_newer_edit_and_redirect() {
        fixture(|s| {
            let mut r = s
                .apply(s.snapshot().unwrap().0, b"selected", "A".into())
                .unwrap();
            fs::write(&s.target, b"external").unwrap();
            assert!(s.finish(&mut r, true).is_err());
            assert_eq!(fs::read(&s.target).unwrap(), b"external");
            fs::remove_file(&s.target).unwrap();
            std::os::unix::fs::symlink(s.journal(), &s.target).unwrap();
            assert!(s.snapshot().is_err());
        })
    }
    #[test]
    fn before_replace_and_after_restore_are_recoverable() {
        fixture(|s| {
            let (original, prior) = s.snapshot().unwrap();
            let key = unique().unwrap();
            write_new(&s.dir.join(format!("{key}.bak")), &prior, 0o600).unwrap();
            let (tmp, applied) = s.stage(b"pending", &original).unwrap();
            let mut r = Record {
                key,
                original,
                applied,
                phase: "prepared".into(),
                label: "test".into(),
                restore: None,
                online: false,
            };
            s.save(&r).unwrap();
            assert!(!s.check(&s.record().unwrap().unwrap()).unwrap());
            s.commit(&tmp, &r.original, &r.applied).unwrap();
            assert!(s
                .apply(r.applied.clone(), b"new", "blocked".into())
                .is_err());
            let (tmp, restored) = s.stage(&prior, &r.applied).unwrap();
            r.restore = Some(restored.clone());
            s.save(&r).unwrap();
            s.commit(&tmp, &r.applied, &restored).unwrap();
            let mut interrupted = s.record().unwrap().unwrap();
            s.finish(&mut interrupted, true).unwrap();
            assert_eq!(s.snapshot().unwrap().0, restored);
        })
    }
    #[test]
    fn backup_and_stage_failure_never_publish() {
        fixture(|s| {
            let (prior, _) = s.snapshot().unwrap();
            let mut invalid = prior.clone();
            invalid.dir = [0, 0];
            assert!(s.stage(b"test", &invalid).is_err());
            fs::remove_dir(&s.dir).unwrap();
            assert!(s.apply(prior.clone(), b"test", "failed".into()).is_err());
            assert_eq!(s.snapshot().unwrap().0, prior);
        })
    }
    #[test]
    fn five_backups_and_missing_backup() {
        fixture(|s| {
            for _ in 0..6 {
                let mut r = s
                    .apply(s.snapshot().unwrap().0, b"new", "A".into())
                    .unwrap();
                s.finish(&mut r, false).unwrap();
            }
            assert_eq!(fs::read_dir(&s.dir).unwrap().count(), 6);
            let mut r = s.record().unwrap().unwrap();
            fs::remove_file(s.dir.join(format!("{}.bak", r.key))).unwrap();
            assert!(s.finish(&mut r, true).is_err());
        })
    }
}
