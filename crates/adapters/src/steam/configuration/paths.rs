use super::super::files::{check_root, io_error, Directory};
use cm_domain::configuration::ConfigurationError as Error;
use cm_domain::discovery::DiscoveryError;
use std::ffi::{CString, OsStr};
use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

pub(super) struct Location {
    pub path: PathBuf,
    pub directory: Directory,
}

pub(super) fn canonical_root(path: &Path) -> Result<Directory, DiscoveryError> {
    check_root(path)?;
    let mut directory = Directory::from_file(File::open("/").map_err(io_error)?)?;
    for component in path.components() {
        if let Component::Normal(name) = component {
            directory = Directory::from_file(directory.entry(name)?)?;
        }
    }
    Ok(directory)
}

pub(super) fn accessible(directory: &Directory, writable: bool) -> Result<(), DiscoveryError> {
    let mode = directory.metadata()?.mode();
    let mut access = libc::R_OK | libc::X_OK;
    if writable {
        access |= libc::W_OK;
    }
    if mode & 0o444 == 0 || mode & 0o111 == 0 || (writable && mode & 0o222 == 0) {
        return Err(DiscoveryError::Inaccessible);
    }
    let path = CString::new(directory.descriptor().as_os_str().as_encoded_bytes()).unwrap();
    if unsafe { libc::access(path.as_ptr(), access) } != 0 {
        return Err(DiscoveryError::Inaccessible);
    }
    Ok(())
}

pub(super) struct Resolver<'a> {
    pub prefix: &'a Path,
    pub external: &'a [PathBuf],
    pub pending: &'a mut Option<PathBuf>,
    pub hops: usize,
}

impl Resolver<'_> {
    fn root(&self, path: &Path) -> Result<&Path, Error> {
        std::iter::once(self.prefix)
            .chain(self.external.iter().map(PathBuf::as_path))
            .find(|root| check_root(root).is_ok() && path.starts_with(root))
            .ok_or(Error::OutsideApprovedRoots)
    }

    pub fn resolve(&mut self, start: Location, path: &Path) -> Result<Location, Error> {
        self.walk(start, path, &mut Vec::new())
    }

    fn walk(
        &mut self,
        mut current: Location,
        path: &Path,
        active: &mut Vec<(u64, u64)>,
    ) -> Result<Location, Error> {
        let mut remaining = path;
        if path.is_absolute() {
            if self.root(path).is_err() && check_root(path).is_ok() {
                *self.pending = Some(path.to_owned());
                return Err(Error::OutsideApprovedRoots);
            }
            let root = self.root(path)?;
            current = Location {
                path: root.to_owned(),
                directory: canonical_root(root)?,
            };
            accessible(&current.directory, false)?;
            remaining = path.strip_prefix(root).unwrap();
        }
        for component in remaining.components() {
            match component {
                Component::CurDir => continue,
                Component::ParentDir => {
                    current.path.pop();
                    self.root(&current.path)?;
                    current.directory = canonical_root(&current.path)?;
                }
                Component::Normal(name) => {
                    current = self.child(current, name, active)?;
                }
                _ => return Err(Error::OutsideApprovedRoots),
            }
            accessible(&current.directory, false)?;
        }
        Ok(current)
    }

    fn child(
        &mut self,
        mut current: Location,
        name: &OsStr,
        active: &mut Vec<(u64, u64)>,
    ) -> Result<Location, Error> {
        let file = current.directory.entry(name)?;
        let metadata = file.metadata().map_err(io_error)?;
        if !metadata.is_symlink() {
            current.directory = Directory::from_file(file)?;
            current.path.push(name);
            return Ok(current);
        }
        let id = (metadata.dev(), metadata.ino());
        if active.contains(&id) {
            return Err(Error::LinkCycle);
        }
        if self.hops >= 32 {
            return Err(Error::TooManyLinks);
        }
        self.hops += 1;
        active.push(id);
        let link = current.directory.descriptor().join(name);
        let target = fs::read_link(link).map_err(io_error)?;
        let destination = self.walk(current, &target, active)?;
        active.pop();
        Ok(destination)
    }
}
