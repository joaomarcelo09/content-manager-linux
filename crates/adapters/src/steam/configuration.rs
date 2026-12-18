mod paths;

use super::files::{io_error, Directory};
use super::{install_name, Native};
use cm_domain::configuration::{
    Compatibility, Configuration, ConfigurationError as Error, MutationReadiness,
};
use cm_domain::discovery::DiscoveryError;
use paths::{accessible, canonical_root, Location, Resolver};
use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub struct Inspection {
    pub browsable_installation: Option<PathBuf>,
    pub compatibility: Compatibility,
    pub pending_root: Option<PathBuf>,
    pub prefix_version: Option<String>,
    destination: Result<Confirmation, Error>,
}

pub struct Confirmation {
    configuration: Configuration,
    identities: Vec<(u64, u64)>,
    _directories: Vec<Directory>,
}

impl Inspection {
    pub fn directory_ids(&self) -> Option<&[(u64, u64)]> {
        self.destination
            .as_ref()
            .ok()
            .map(|c| c.identities.as_slice())
    }

    pub fn configuration(&self) -> Result<&Configuration, &Error> {
        self.destination.as_ref().map(|d| &d.configuration)
    }

    pub fn mutation(&self, approval: Option<&Confirmation>) -> MutationReadiness {
        let Ok(current) = &self.destination else {
            return MutationReadiness::Blocked;
        };
        if approval.is_some_and(|prior| {
            prior.configuration == current.configuration && prior.identities == current.identities
        }) {
            MutationReadiness::Confirmed
        } else {
            MutationReadiness::ConsentRequired
        }
    }

    pub fn confirm(self) -> Result<Confirmation, Error> {
        self.destination
    }
}

impl Native {
    pub fn inspect_configuration(
        &self,
        installation: &Path,
        approved_library: &Path,
        approved_destinations: &[PathBuf],
    ) -> Inspection {
        let mut result = Inspection {
            browsable_installation: None,
            compatibility: Compatibility::Unknown,
            pending_root: None,
            prefix_version: None,
            destination: Err(Error::Unassociated),
        };
        result.destination = associate(installation, approved_library).and_then(|(game, apps)| {
            result.browsable_installation = Some(installation.to_owned());
            let data = apps
                .directory("compatdata")
                .and_then(|dir| dir.directory("244210"))
                .map_err(missing_prefix)?;
            accessible(&data, false)?;
            result.prefix_version = prefix_version(&data);
            let prefix = data.directory("pfx").map_err(missing_prefix)?;
            let path = approved_library.join("steamapps/compatdata/244210/pfx");
            inspect(
                installation,
                game,
                prefix,
                path,
                approved_destinations,
                &mut result.pending_root,
            )
        });
        result
    }
}

fn associate(installation: &Path, library: &Path) -> Result<(Directory, Directory), Error> {
    let apps = canonical_root(library)?.directory("steamapps")?;
    let manifest = apps.read("appmanifest_244210.acf", "AppState")?;
    let name = install_name(&manifest)?;
    if installation != library.join("steamapps/common").join(name) {
        return Err(Error::Unassociated);
    }
    let game = apps.directory("common")?.directory(name)?;
    game.validate()?;
    Ok((game, apps))
}

fn inspect(
    installation: &Path,
    game: Directory,
    prefix: Directory,
    path: PathBuf,
    external: &[PathBuf],
    pending: &mut Option<PathBuf>,
) -> Result<Confirmation, Error> {
    accessible(&prefix, false)?;
    let drive = prefix.directory("drive_c").map_err(missing_prefix)?;
    accessible(&drive, false)?;
    let users = drive.directory("users").map_err(missing_prefix)?;
    let user = unique_user(users, path.join("drive_c/users"))?;
    let mut resolver = Resolver {
        prefix: &path,
        external,
        pending,
        hops: 0,
    };
    let documents = resolver
        .resolve(user, Path::new("Documents"))
        .map_err(|error| missing(error, Error::MissingDocuments))?;
    accessible(&documents.directory, false)?;
    let docs = documents.directory;
    let start = Location {
        path: documents.path.clone(),
        directory: docs.try_clone()?,
    };
    let config = resolver
        .resolve(start, Path::new("Assetto Corsa"))
        .map_err(|error| missing(error, Error::MissingConfiguration))?;
    accessible(&config.directory, true)?;
    let directories = vec![game, prefix, docs, config.directory];
    let mut identities = Vec::new();
    for directory in &directories {
        let metadata = directory.metadata()?;
        identities.push((metadata.dev(), metadata.ino()));
    }
    Ok(Confirmation {
        configuration: Configuration {
            installation: installation.to_owned(),
            prefix: path,
            documents: documents.path,
            directory: config.path,
        },
        identities,
        _directories: directories,
    })
}

fn missing_prefix(error: DiscoveryError) -> Error {
    missing(error.into(), Error::MissingPrefix)
}

fn missing(error: Error, absent: Error) -> Error {
    if error == Error::Inspection(DiscoveryError::Missing) {
        absent
    } else {
        error
    }
}

fn unique_user(users: Directory, path: PathBuf) -> Result<Location, Error> {
    accessible(&users, false)?;
    let mut found = None;
    let mut has_user = false;
    for entry in fs::read_dir(users.descriptor()).map_err(io_error)? {
        let name = entry.map_err(io_error)?.file_name();
        // Proton creates a shared Public/Documents alongside the actual user profile.
        if name == "Public" {
            continue;
        }
        let file = users.entry(&name)?;
        if file.metadata().map_err(io_error)?.is_file() {
            continue;
        }
        let directory = Directory::from_file(file)?;
        accessible(&directory, false)?;
        has_user = true;
        match directory.entry("Documents".as_ref()) {
            Err(DiscoveryError::Missing) => continue,
            Err(error) => return Err(error.into()),
            Ok(_) if found.is_some() => return Err(Error::AmbiguousUsers),
            Ok(_) => {
                found = Some(Location {
                    path: path.join(name),
                    directory,
                });
            }
        }
    }
    if has_user {
        found.ok_or(Error::MissingDocuments)
    } else {
        Err(Error::MissingUser)
    }
}

fn prefix_version(data: &Directory) -> Option<String> {
    let mut input = String::new();
    data.regular("version")
        .ok()?
        .take(257)
        .read_to_string(&mut input)
        .ok()?;
    let version = input.trim();
    if input.len() > 256 || version.is_empty() || version.chars().any(char::is_control) {
        return None;
    }
    Some(version.to_owned())
}
