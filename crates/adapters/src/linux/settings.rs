use crate::ac::files::Directory;
use cm_domain::{content::Problem, Locations};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const NAME: &str = "installation.json";
const LIMIT: usize = 16 * 1024;
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
static NEXT: AtomicU64 = AtomicU64::new(0);

fn owned(metadata: &fs::Metadata) -> Result<(), Problem> {
    let owner = unsafe { libc::geteuid() };
    if metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(Problem::UnsafePath);
    }
    Ok(())
}

fn directory(locations: &Locations, create: bool) -> Result<Directory, Problem> {
    let path = &locations.config;
    if path.file_name().and_then(|name| name.to_str()) != Some("content-manager-linux") {
        return Err(Problem::UnsafePath);
    }
    if create {
        let parent = Directory::cache(path.parent().ok_or(Problem::UnsafePath)?)?;
        let target = parent.path().join("content-manager-linux");
        match fs::DirBuilder::new().mode(0o700).create(target) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(Problem::Inaccessible),
        }
    }
    let dir = Directory::root(path)?;
    owned(&fs::metadata(dir.path()).map_err(|_| Problem::Inaccessible)?)?;
    Ok(dir)
}

fn lock(dir: &Directory) -> Result<File, Problem> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NONBLOCK)
        .open(dir.path())
        .map_err(|_| Problem::Inaccessible)?;
    let start = Instant::now();
    let mut delay = Duration::from_millis(1);
    while start.elapsed() < LOCK_TIMEOUT {
        match file.try_lock() {
            Ok(()) => {
                owned(&file.metadata().map_err(|_| Problem::Inaccessible)?)?;
                return Ok(file);
            }
            Err(TryLockError::WouldBlock) => {
                thread::sleep(delay.min(LOCK_TIMEOUT.saturating_sub(start.elapsed())));
                delay = (delay * 2).min(Duration::from_millis(8));
            }
            Err(TryLockError::Error(_)) => return Err(Problem::Inaccessible),
        }
    }
    Err(Problem::Inaccessible)
}

pub fn load(locations: &Locations) -> Result<Vec<u8>, Problem> {
    let dir = directory(locations, false)?;
    let _lock = lock(&dir)?;
    let file = dir.regular(NAME)?;
    owned(&file.metadata().map_err(|_| Problem::Inaccessible)?)?;
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Problem::Inaccessible)?;
    if bytes.len() > LIMIT {
        return Err(Problem::TooLarge);
    }
    Ok(bytes)
}

pub fn save(locations: &Locations, bytes: &[u8]) -> Result<(), Problem> {
    if bytes.len() > LIMIT {
        return Err(Problem::TooLarge);
    }
    let dir = directory(locations, true)?;
    let _lock = lock(&dir)?;
    match dir.regular(NAME) {
        Ok(file) => owned(&file.metadata().map_err(|_| Problem::Inaccessible)?)?,
        Err(Problem::Missing) => {}
        Err(error) => return Err(error),
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = dir
        .path()
        .join(format!(".installation-{}-{id}", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|_| Problem::Inaccessible)?;
    let result = file
        .write_all(bytes)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&temp, dir.path().join(NAME)));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|_| Problem::Inaccessible)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::sync::Barrier;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("cm-settings-{}-{id}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }

        fn locations(&self) -> Locations {
            Locations {
                config: self.0.join("config/content-manager-linux"),
                data: self.0.join("data/content-manager-linux"),
                cache: self.0.join("cache/content-manager-linux"),
                state: self.0.join("state/content-manager-linux"),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn concurrent_replacements_only_return_complete_payloads() {
        let fixture = Fixture::new();
        let locations = fixture.locations();
        let writers = 8;
        let rounds = 60;
        let payloads: Vec<_> = (0..writers * rounds)
            .map(|id| format!("{id:0280}").into_bytes())
            .collect();
        save(&locations, &payloads[0]).unwrap();
        let barrier = Barrier::new(writers + 1);
        thread::scope(|scope| {
            for batch in payloads.chunks(rounds) {
                let barrier = &barrier;
                let locations = &locations;
                let payloads = &payloads;
                scope.spawn(move || {
                    barrier.wait();
                    for bytes in batch {
                        save(locations, bytes).unwrap();
                        assert!(payloads.contains(&load(locations).unwrap()));
                    }
                });
            }
            barrier.wait();
            for _ in 0..rounds {
                assert!(payloads.contains(&load(&locations).unwrap()));
            }
        });
        assert_eq!(fs::read_dir(&locations.config).unwrap().count(), 1);
    }

    #[test]
    fn contention_times_out_without_replacing_settings() {
        let fixture = Fixture::new();
        let locations = fixture.locations();
        save(&locations, b"original").unwrap();
        let held = lock(&directory(&locations, false).unwrap()).unwrap();
        let start = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| assert_eq!(load(&locations), Err(Problem::Inaccessible)));
            assert_eq!(save(&locations, b"blocked"), Err(Problem::Inaccessible));
        });
        assert!(start.elapsed() >= LOCK_TIMEOUT);
        assert!(start.elapsed() < LOCK_TIMEOUT + Duration::from_secs(3));
        drop(held);
        assert_eq!(load(&locations).unwrap(), b"original");
        save(&locations, b"updated").unwrap();
    }

    #[test]
    fn unsafe_entries_are_refused_by_readers_and_writers() {
        let fixture = Fixture::new();
        let locations = fixture.locations();
        let path = locations.config.join(NAME);
        let target = fixture.0.join("target");
        let refused = |problem| {
            assert_eq!(load(&locations).unwrap_err(), problem);
            assert_eq!(save(&locations, b"replacement").unwrap_err(), problem);
        };
        fs::write(&target, b"original").unwrap();
        directory(&locations, true).unwrap();
        symlink(&target, &path).unwrap();
        refused(Problem::UnsafePath);
        fs::remove_file(&path).unwrap();
        fs::hard_link(&target, &path).unwrap();
        refused(Problem::UnsafePath);
        fs::remove_file(&path).unwrap();
        let socket = UnixListener::bind(&path).unwrap();
        refused(Problem::InvalidFileType);
        drop(socket);
        fs::remove_file(&path).unwrap();
        save(&locations, b"settings").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
        refused(Problem::UnsafePath);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(&locations.config, fs::Permissions::from_mode(0o777)).unwrap();
        refused(Problem::UnsafePath);
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(fs::read(&path).unwrap(), b"settings");
    }

    #[test]
    fn missing_and_oversized_settings_keep_their_errors() {
        let fixture = Fixture::new();
        let locations = fixture.locations();
        assert_eq!(load(&locations), Err(Problem::Missing));
        let bytes = vec![0; LIMIT + 1];
        save(&locations, &bytes[..LIMIT]).unwrap();
        assert_eq!(save(&locations, &bytes), Err(Problem::TooLarge));
        assert_eq!(load(&locations).unwrap(), &bytes[..LIMIT]);
        fs::write(locations.config.join(NAME), bytes).unwrap();
        assert_eq!(load(&locations), Err(Problem::TooLarge));
    }
}
