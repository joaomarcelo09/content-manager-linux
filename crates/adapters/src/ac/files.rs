use cm_domain::content::{Problem, Source, Warning};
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
            directory = directory.directory(name.to_str().ok_or(Problem::UnsafePath)?)?;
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
        entry: io::Result<fs::DirEntry>,
        source: &Source,
    ) -> Result<Option<(String, Self)>, Problem> {
        let entry = entry.map_err(io_error)?;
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
        mut visit: impl FnMut(String, Self) -> T,
    ) -> Vec<T> {
        let entries = match fs::read_dir(descriptor(&self.0)) {
            Ok(entries) => entries,
            Err(_) => {
                warnings.push(Warning {
                    source,
                    problem: Problem::Inaccessible,
                });
                return Vec::new();
            }
        };
        let mut entries: Vec<_> = entries.collect();
        entries.sort_by_key(|entry| entry.as_ref().ok().map(fs::DirEntry::file_name));
        let mut items = Vec::new();
        for entry in entries {
            match self.child(entry, &source) {
                Ok(Some((name, directory))) => items.push(visit(name, directory)),
                Ok(None) => {}
                Err(problem) => warnings.push(Warning {
                    source: source.clone(),
                    problem,
                }),
            }
        }
        items
    }
}
