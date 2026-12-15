use super::{metadata, ContentRoot, Directory};
use cm_domain::content::{ContentIndex, LayoutKind, Problem};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const VERSION: &[u8] = b"CM-INDEX-1\n";
const LIMIT: u64 = 8 * 1024 * 1024;

pub(super) struct Cache {
    directory: Directory,
    key: [u8; 32],
    name: String,
}

pub(super) struct Pending {
    cache: Cache,
    path: PathBuf,
    file: fs::File,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Pending {
    pub(super) fn publish(self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let Ok(staged) = self.path.symlink_metadata() else {
            return false;
        };
        let Ok(original) = self.file.metadata() else {
            return false;
        };
        let replaced = staged.ino() != original.ino() || staged.dev() != original.dev();
        if replaced || staged.nlink() != 1 {
            return false;
        }
        if !self.cache.writable() {
            return false;
        }
        let target = self.cache.directory.path().join(&self.cache.name);
        fs::rename(&self.path, target).is_ok()
    }
}

impl Cache {
    pub(super) fn open(base: &Path, path: &Path, root: &ContentRoot) -> Option<Self> {
        if base.file_name()? != "content-manager-linux" {
            return None;
        }
        if base.starts_with(path) || path.starts_with(base) {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(path.as_os_str().as_encoded_bytes());
        for (device, inode) in root.identity().ok()? {
            hash.update(device.to_le_bytes());
            hash.update(inode.to_le_bytes());
        }
        let key: [u8; 32] = hash.finalize().into();
        let mut name = String::from("index-");
        for byte in key {
            use std::fmt::Write;
            write!(name, "{byte:02x}").ok()?;
        }
        Some(Self {
            directory: Directory::cache(base).ok()?,
            key,
            name,
        })
    }

    fn writable(&self) -> bool {
        matches!(
            self.directory.regular(&self.name),
            Ok(_) | Err(Problem::Missing)
        )
    }

    pub(super) fn load(&self) -> Option<ContentIndex> {
        let file = self.directory.regular(&self.name).ok()?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        let data = bytes.strip_prefix(VERSION)?.strip_prefix(&self.key[..])?;
        let checksum = data.get(..32)?;
        let body = &data[32..];
        if checksum != &Sha256::digest(body)[..] {
            return None;
        }
        let index = serde_json::from_slice(body).ok()?;
        valid(&index).then_some(index)
    }

    pub(super) fn stage(self, index: &ContentIndex) -> Option<Pending> {
        if !self.writable() {
            return None;
        }
        let mut body = Bounded(Vec::new());
        serde_json::to_writer(&mut body, index).ok()?;
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(".index-{}-{id}", std::process::id());
        let path = self.directory.path().join(name);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .ok()?;
        let mut pending = Pending {
            cache: self,
            path,
            file,
        };
        let file = &mut pending.file;
        file.write_all(VERSION).ok()?;
        file.write_all(&pending.cache.key).ok()?;
        file.write_all(&Sha256::digest(&body.0)).ok()?;
        file.write_all(&body.0).ok()?;
        file.sync_all().ok()?;
        Some(pending)
    }
}

struct Bounded(Vec<u8>);

impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len() + bytes.len() + VERSION.len() + 64 > LIMIT as usize {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn folder(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\', ':', '\0'])
}

fn display(name: &str) -> bool {
    !name.is_empty() && name.len() <= metadata::MAX_BYTES as usize
}

fn ordered<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    names.is_sorted_by(|left, right| left < right)
}

fn valid(index: &ContentIndex) -> bool {
    if !ordered(index.cars.iter().map(|car| car.id.0.as_str())) {
        return false;
    }
    if !ordered(index.tracks.iter().map(|track| track.id.0.as_str())) {
        return false;
    }
    for car in &index.cars {
        if !folder(&car.id.0) || !display(&car.name) {
            return false;
        }
        if !ordered(car.skins.iter().map(|skin| skin.id.folder.as_str())) {
            return false;
        }
        for skin in &car.skins {
            if skin.id.car != car.id || !folder(&skin.id.folder) || !display(&skin.name) {
                return false;
            }
        }
    }
    for track in &index.tracks {
        if !folder(&track.id.0) || !display(&track.name) || track.layouts.is_empty() {
            return false;
        }
        let names = track.layouts.iter().map(|layout| match &layout.id.kind {
            LayoutKind::Default => "",
            LayoutKind::Named(name) => name.as_str(),
        });
        if !ordered(names) {
            return false;
        }
        for layout in &track.layouts {
            if layout.id.track != track.id || !display(&layout.name) {
                return false;
            }
            if let LayoutKind::Named(name) = &layout.id.kind {
                if !folder(name) {
                    return false;
                }
            }
        }
    }
    true
}
