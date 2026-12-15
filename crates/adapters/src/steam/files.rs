use super::keyvalues::{parse, Value};
use cm_domain::discovery::DiscoveryError as Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn io_error(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::NotFound => Error::Missing,
        _ => Error::Inaccessible,
    }
}

pub(super) fn check_root(path: &Path) -> Result<(), Error> {
    if !path.is_absolute() || path.parent().is_none() {
        return Err(Error::UnsafePath);
    }
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(Error::UnsafePath);
    }
    Ok(())
}

pub(super) fn check_name(name: &str) -> Result<(), Error> {
    if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\\', ':']) {
        return Err(Error::UnsafePath);
    }
    Ok(())
}

fn descriptor(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

pub(super) struct Directory(File);

impl Directory {
    pub(super) fn root(path: &Path) -> Result<(PathBuf, Self), Error> {
        check_root(path)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY)
            .open(path)
            .map_err(io_error)?;
        let canonical = fs::read_link(descriptor(&file)).map_err(io_error)?;
        check_root(&canonical)?;
        Ok((canonical, Self(file)))
    }

    pub(super) fn descriptor(&self) -> PathBuf {
        descriptor(&self.0)
    }

    pub(super) fn try_clone(&self) -> Result<Self, Error> {
        self.0.try_clone().map(Self).map_err(io_error)
    }

    pub(super) fn metadata(&self) -> Result<fs::Metadata, Error> {
        self.0.metadata().map_err(io_error)
    }

    pub(super) fn entry(&self, name: &std::ffi::OsStr) -> Result<File, Error> {
        if Path::new(name).file_name() != Some(name) {
            return Err(Error::UnsafePath);
        }
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(descriptor(&self.0).join(name))
            .map_err(io_error)
    }

    fn child(&self, name: &str) -> Result<File, Error> {
        check_name(name)?;
        let file = self.entry(name.as_ref())?;
        if file.metadata().map_err(io_error)?.is_symlink() {
            return Err(Error::UnsafePath);
        }
        Ok(file)
    }

    pub(super) fn directory(&self, name: &str) -> Result<Self, Error> {
        Self::from_file(self.child(name)?)
    }

    pub(super) fn from_file(file: File) -> Result<Self, Error> {
        if !file.metadata().map_err(io_error)?.is_dir() {
            return Err(Error::InvalidFileType);
        }
        Ok(Self(file))
    }

    pub(super) fn regular(&self, name: &str) -> Result<File, Error> {
        let file = self.child(name)?;
        if !file.metadata().map_err(io_error)?.is_file() {
            return Err(Error::InvalidFileType);
        }
        File::open(descriptor(&file)).map_err(io_error)
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        self.regular("acs.exe")?;
        let content = self.directory("content")?;
        for name in ["cars", "tracks"] {
            let directory = content.directory(name)?;
            File::open(descriptor(&directory.0).join(".")).map_err(io_error)?;
        }
        Ok(())
    }

    pub(super) fn read(&self, name: &str, section: &str) -> Result<Value, Error> {
        let file = self.regular(name)?;
        if file.metadata().map_err(io_error)?.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        let input = std::str::from_utf8(&bytes).map_err(|_| Error::Malformed)?;
        parse(input, section)
    }
}
