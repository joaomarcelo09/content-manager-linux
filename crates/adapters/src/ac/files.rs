use cm_domain::content::{Problem, Source, Warning};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

fn io_error(error: io::Error) -> Problem {
    match error.kind() {
        io::ErrorKind::NotFound => Problem::Missing,
        _ => Problem::Inaccessible,
    }
}

fn descriptor(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

pub(super) struct Directory(File);

impl Directory {
    pub(super) fn root(path: &Path) -> Result<Self, Problem> {
        Self::walk(path, false)
    }

    pub(super) fn cache(path: &Path) -> Result<Self, Problem> {
        Self::walk(path, true)
    }

    pub(super) fn path(&self) -> PathBuf {
        descriptor(&self.0)
    }

    pub(super) fn identity(&self) -> Result<(u64, u64), Problem> {
        let metadata = self.0.metadata().map_err(io_error)?;
        Ok((metadata.dev(), metadata.ino()))
    }

    fn walk(path: &Path, create: bool) -> Result<Self, Problem> {
        if !path.is_absolute() || path.parent().is_none() {
            return Err(Problem::UnsafePath);
        }
        if path.components().any(|part| part == Component::ParentDir) {
            return Err(Problem::UnsafePath);
        }
        let mut directory = Self(File::open("/").map_err(io_error)?);
        for component in path.components().skip(1) {
            let Component::Normal(name) = component else {
                return Err(Problem::UnsafePath);
            };
            let name = name.to_str().ok_or(Problem::UnsafePath)?;
            directory = match directory.directory(name) {
                Err(Problem::Missing) if create => {
                    match fs::create_dir(directory.path().join(name)) {
                        Ok(()) => {}
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(error) => return Err(io_error(error)),
                    }
                    directory.directory(name)?
                }
                result => result?,
            };
        }
        Ok(directory)
    }

    fn entry(&self, name: &str) -> Result<File, Problem> {
        if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\\', ':', '\0']) {
            return Err(Problem::UnsafePath);
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(descriptor(&self.0).join(name))
            .map_err(io_error)?;
        if file.metadata().map_err(io_error)?.is_symlink() {
            return Err(Problem::UnsafePath);
        }
        Ok(file)
    }

    pub(super) fn directory(&self, name: &str) -> Result<Self, Problem> {
        let file = self.entry(name)?;
        if !file.metadata().map_err(io_error)?.is_dir() {
            return Err(Problem::InvalidFileType);
        }
        Ok(Self(file))
    }

    pub(super) fn regular(&self, name: &str) -> Result<File, Problem> {
        let file = self.entry(name)?;
        let metadata = file.metadata().map_err(io_error)?;
        if !metadata.is_file() {
            return Err(Problem::InvalidFileType);
        }
        if metadata.nlink() != 1 {
            return Err(Problem::UnsafePath);
        }
        File::open(descriptor(&file)).map_err(io_error)
    }

    fn child(
        &self,
        entry: fs::DirEntry,
        source: &Source,
    ) -> Result<Option<(String, Self)>, Problem> {
        if *source == Source::Layouts && entry.file_name() == "ui_track.json" {
            return Ok(None);
        }
        if entry.file_type().map_err(io_error)?.is_file() {
            return Ok(None);
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| Problem::UnsafePath)?;
        let directory = self.directory(&name)?;
        Ok(Some((name, directory)))
    }

    pub(super) fn children<T>(
        &self,
        source: Source,
        warnings: &mut Vec<Warning>,
        step: &mut dyn FnMut() -> bool,
        mut visit: impl FnMut(String, Self, &mut dyn FnMut() -> bool) -> T,
    ) -> (Vec<T>, bool) {
        if !step() {
            return (Vec::new(), false);
        }
        let entries = match fs::read_dir(descriptor(&self.0)) {
            Ok(entries) => entries,
            Err(_) => {
                warnings.push(Warning {
                    source,
                    problem: Problem::Inaccessible,
                });
                return (Vec::new(), false);
            }
        };
        let mut ordered = BTreeMap::new();
        let mut complete = true;
        for entry in entries {
            if !step() {
                return (Vec::new(), false);
            }
            match entry {
                Ok(entry) => {
                    ordered.insert(entry.file_name(), entry);
                }
                Err(_) => {
                    complete = false;
                    warnings.push(Warning {
                        source: source.clone(),
                        problem: Problem::Inaccessible,
                    });
                }
            }
        }
        let mut items = Vec::new();
        for entry in ordered.into_values() {
            if !step() {
                return (items, false);
            }
            match self.child(entry, &source) {
                Ok(Some((name, directory))) => items.push(visit(name, directory, step)),
                Ok(None) => {}
                Err(problem) => warnings.push(Warning {
                    source: source.clone(),
                    problem,
                }),
            }
        }
        (items, complete)
    }
}
