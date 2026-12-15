mod configuration;
mod files;
mod keyvalues;

use cm_domain::discovery::{
    Discovery, DiscoveryError as Error, DiscoveryIssue, DiscoverySource as Source, SteamDiscovery,
};
use cm_domain::{Integration, Steam};
pub use configuration::{Confirmation, Inspection};
use files::{check_name, check_root, Directory};
use keyvalues::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct Unconfigured;

impl Steam for Unconfigured {
    fn integration(&self) -> Integration {
        Integration::NotConfigured
    }
}

pub struct Native;

pub fn native_roots(home: &Path, data_home: Option<&Path>) -> Result<Vec<PathBuf>, Error> {
    check_root(home)?;
    let mut roots = vec![
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
    ];
    if let Some(data) = data_home.filter(|path| path.is_absolute()) {
        check_root(data)?;
        let root = data.join("Steam");
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    Ok(roots)
}

impl SteamDiscovery for Native {
    fn discover(&self, roots: &[PathBuf], approved_libraries: &[PathBuf]) -> Discovery {
        let mut scan = Scan::default();
        let approved = roots
            .iter()
            .chain(approved_libraries)
            .map(PathBuf::as_path)
            .collect();
        for (index, root) in roots.iter().enumerate() {
            scan.root = index;
            if let Err(error) = scan.steam(root, &approved) {
                scan.issue(Source::SteamRoot, error);
            }
        }
        scan.result
    }

    fn validate_manual(&self, installation: &Path) -> Result<PathBuf, Error> {
        let (path, directory) = Directory::root(installation)?;
        directory.validate()?;
        Ok(path)
    }
}

#[derive(Default)]
struct Scan {
    root: usize,
    steam_roots: HashSet<PathBuf>,
    libraries: HashSet<PathBuf>,
    pending: HashSet<PathBuf>,
    result: Discovery,
}

impl Scan {
    fn issue(&mut self, source: Source, error: Error) {
        self.result.issues.push(DiscoveryIssue {
            root: self.root,
            source,
            error,
        });
    }

    fn steam(&mut self, root: &Path, approved: &HashSet<&Path>) -> Result<(), Error> {
        let (path, steam) = Directory::root(root)?;
        if !self.steam_roots.insert(path.clone()) {
            return Ok(());
        }
        let apps = steam.directory("steamapps")?;
        self.library(0, path, &apps);
        match apps.read("libraryfolders.vdf", "libraryfolders") {
            Ok(folders) => self.folders(folders.entries()?, approved),
            Err(error) => self.issue(Source::LibraryFolders, error),
        }
        Ok(())
    }

    fn folders(&mut self, entries: &[(String, Value)], approved: &HashSet<&Path>) {
        let mut seen = HashSet::new();
        let mut duplicates = HashSet::new();
        if entries.len() > 1024 {
            self.issue(Source::LibraryFolders, Error::TooManyEntries);
            return;
        }
        for (key, _) in entries {
            if let Ok(id) = key.parse::<u32>() {
                if !seen.insert(id) {
                    duplicates.insert(id);
                }
            }
        }
        for (key, value) in entries {
            if matches!(key.as_str(), "TimeNextStatsReport" | "ContentStatsID") {
                continue;
            }
            let Ok(id) = key.parse::<u32>() else {
                self.issue(Source::LibraryFolders, Error::Malformed);
                continue;
            };
            if duplicates.contains(&id) {
                self.issue(Source::Library(id), Error::Malformed);
                continue;
            }
            if let Err(error) = self.additional(id, value, approved) {
                self.issue(Source::Library(id), error);
            }
        }
    }

    fn additional(
        &mut self,
        id: u32,
        value: &Value,
        approved: &HashSet<&Path>,
    ) -> Result<(), Error> {
        let path = match value {
            Value::Text(text) => PathBuf::from(text),
            Value::Object(_) => PathBuf::from(value.field("path")?),
        };
        check_root(&path)?;
        if self.libraries.contains(&path) {
            return Ok(());
        }
        if !approved.contains(path.as_path()) {
            if self.pending.insert(path.clone()) {
                self.result.pending_libraries.push(path);
                return Err(Error::ApprovalRequired);
            }
            return Ok(());
        }
        let (canonical, library) = Directory::root(&path)?;
        self.library(id, canonical, &library.directory("steamapps")?);
        Ok(())
    }

    fn library(&mut self, id: u32, path: PathBuf, apps: &Directory) {
        if !self.libraries.insert(path.clone()) {
            return;
        }
        let manifest = match apps.read("appmanifest_244210.acf", "AppState") {
            Ok(manifest) => manifest,
            Err(error) => {
                self.issue(Source::Manifest(id), error);
                return;
            }
        };
        let name = match install_name(&manifest) {
            Ok(name) => name,
            Err(error) => {
                self.issue(Source::Manifest(id), error);
                return;
            }
        };
        let installation = apps.directory("common").and_then(|dir| dir.directory(name));
        match installation.and_then(|dir| dir.validate()) {
            Ok(()) => {
                let installation = path.join("steamapps/common").join(name);
                self.result.candidates.push(installation);
            }
            Err(error) => self.issue(Source::Installation(id), error),
        }
    }
}

fn install_name(manifest: &Value) -> Result<&str, Error> {
    if manifest.field("appid")? != "244210" {
        return Err(Error::WrongAppId);
    }
    let name = manifest.field("installdir")?;
    check_name(name)?;
    Ok(name)
}
