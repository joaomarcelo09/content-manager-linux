use crate::diagnostics::SetupCode;
use crate::library::Error;
use cm_adapters::linux::{settings, Xdg};
use cm_adapters::steam::{native_roots, Confirmation, Inspection, Native};
use cm_domain::configuration::{ConfigurationError, MutationReadiness};
use cm_domain::content::Problem;
use cm_domain::discovery::{DiscoveryError, SteamDiscovery};
use cm_domain::{LocationProvider, Locations};
use serde::{Deserialize, Serialize};
use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    #[serde(rename = "version")]
    _version: u8,
    revision: String,
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    Discover {},
    Select { index: usize },
    Manual { path: String },
    Library { index: usize },
    Inspect {},
    Confirm {},
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    pub(crate) revision: String,
    pub(crate) epoch: u32,
    candidates: Vec<PathBuf>,
    libraries: Vec<PathBuf>,
    incomplete: bool,
    selected: Option<PathBuf>,
    saved: bool,
    notice: Option<&'static str>,
    readiness: Readiness,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Readiness {
    guidance: Option<&'static str>,
    prefix_version: Option<String>,
    pending_root: Option<PathBuf>,
    documents: Option<PathBuf>,
    destination: Option<PathBuf>,
    confirmed: bool,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    version: u8,
    path: PathBuf,
    identities: Vec<(u64, u64, Option<std::time::SystemTime>)>,
    associated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    destination: Option<Destination>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Destination {
    documents: PathBuf,
    directory: PathBuf,
    identities: Vec<(u64, u64)>,
    cfg: (u64, u64, Option<std::time::SystemTime>),
}
impl Destination {
    fn inspect(review: &Inspection) -> Option<Self> {
        let config = review.configuration().ok()?;
        let cfg = config.directory.join("cfg");
        let m = fs::symlink_metadata(&cfg).ok()?;
        if !m.is_dir() || fs::canonicalize(&cfg).ok()? != cfg {
            return None;
        }
        Some(Self {
            documents: config.documents.clone(),
            directory: config.directory.clone(),
            identities: review.directory_ids()?.to_vec(),
            cfg: (m.dev(), m.ino(), m.created().ok()),
        })
    }
}

fn visible(path: &Path) -> bool {
    path.to_str().is_some_and(|text| {
        text.len() <= 4096
            && !text.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
    })
}

impl Selection {
    fn validate(path: &Path, associated: bool) -> Option<Self> {
        if !path.is_absolute() || !visible(path) {
            return None;
        }
        let path = Native.validate_manual(path).ok()?;
        if !visible(&path) {
            return None;
        }
        let mut identities = Vec::new();
        for name in ["", "acs.exe", "content", "content/cars", "content/tracks"] {
            let metadata = fs::symlink_metadata(path.join(name)).ok()?;
            if metadata.is_symlink() {
                return None;
            }
            identities.push((metadata.dev(), metadata.ino(), metadata.created().ok()));
        }
        Some(Self {
            version: 1,
            path,
            identities,
            associated,
            destination: None,
        })
    }

    fn current(&self) -> bool {
        self.version == 1
            && Self::validate(&self.path, self.associated).is_some_and(|current| {
                current.path == self.path && current.identities == self.identities
            })
    }

    fn library(&self) -> Option<&Path> {
        let common = self.path.parent()?;
        let apps = common.parent()?;
        if !self.associated || common.file_name()? != "common" || apps.file_name()? != "steamapps" {
            return None;
        }
        apps.parent()
    }
}

pub(crate) struct Setup {
    pub(crate) locations: Locations,
    pub(crate) view: View,
    roots: Vec<PathBuf>,
    libraries: Vec<PathBuf>,
    candidate_count: usize,
    selected: Option<Selection>,
    external: Vec<PathBuf>,
    review: Option<Inspection>,
    approval: Option<Confirmation>,
}

impl Setup {
    pub(crate) fn native() -> Result<Self, Error> {
        let locations = Xdg.locations().map_err(|_| Error::Unavailable)?;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let data = locations.data.parent();
        let roots = home
            .and_then(|home| native_roots(&home, data).ok())
            .unwrap_or_else(|| data.map(|path| path.join("Steam")).into_iter().collect());
        Ok(Self::start(locations, roots))
    }

    pub(crate) fn start(locations: Locations, roots: Vec<PathBuf>) -> Self {
        let mut setup = Self {
            locations,
            roots,
            view: View::default(),
            libraries: Vec::new(),
            candidate_count: 0,
            selected: None,
            external: Vec::new(),
            review: None,
            approval: None,
        };
        setup.renew();
        setup.discover();
        match settings::load(&setup.locations) {
            Err(Problem::Missing) => setup.choose_single(),
            Ok(bytes) => match serde_json::from_slice::<Selection>(&bytes) {
                Ok(selection) if selection.current() => {
                    setup.replace(Some(selection));
                    setup.view.saved = true;
                }
                _ => {
                    setup.view.notice = Some("Saved installation changed or invalid. Select again.")
                }
            },
            Err(_) => setup.view.notice = Some("Cannot read settings. Check XDG config access."),
        }
        setup.inspect(false);
        if setup
            .selected
            .as_ref()
            .and_then(|s| s.destination.as_ref())
            .is_some_and(|d| {
                setup
                    .review
                    .as_ref()
                    .and_then(Destination::inspect)
                    .as_ref()
                    == Some(d)
            })
        {
            setup.inspect(true);
        }
        setup
    }

    fn renew(&mut self) {
        self.view.revision = format!("{:016x}", RandomState::new().hash_one(self.view.epoch));
    }

    fn discover(&mut self) {
        self.libraries
            .retain(|path| fs::canonicalize(path).ok().as_ref() == Some(path));
        let result = Native.discover(&self.roots, &self.libraries);
        self.view.incomplete = result.issues.iter().any(|issue| {
            !matches!(
                issue.error,
                DiscoveryError::Missing | DiscoveryError::ApprovalRequired
            )
        });
        self.candidate_count = result.candidates.len();
        self.view.candidates = result
            .candidates
            .into_iter()
            .filter(|p| visible(p))
            .collect();
        self.view.incomplete |= self.candidate_count != self.view.candidates.len();
        self.view.libraries = result
            .pending_libraries
            .into_iter()
            .filter(|p| visible(p))
            .collect();
    }

    fn choose_single(&mut self) {
        if let Some(selection) = &self.selected {
            if !selection.associated && self.view.candidates.contains(&selection.path) {
                self.select(selection.path.clone(), true);
            }
        } else if self.candidate_count == 1 && self.view.candidates.len() == 1 {
            self.select(self.view.candidates[0].clone(), true);
        }
    }

    fn select(&mut self, path: PathBuf, candidate: bool) {
        let Some(mut selection) = Selection::validate(&path, candidate) else {
            self.view.notice =
                Some("Invalid installation. Check acs.exe, content/cars and content/tracks.");
            return;
        };
        if candidate && selection.path != path {
            self.view.notice = Some("Installation moved. Discover again.");
            return;
        }
        selection.associated = self.view.candidates.contains(&selection.path);
        let saved = !self.locations.config.starts_with(&selection.path)
            && serde_json::to_vec(&selection)
                .is_ok_and(|bytes| settings::save(&self.locations, &bytes).is_ok());
        self.replace(Some(selection));
        self.view.saved = saved;
    }

    fn replace(&mut self, selection: Option<Selection>) {
        self.view.epoch += 1;
        self.view.saved = false;
        self.view.selected = selection.as_ref().map(|value| value.path.clone());
        self.selected = selection;
        self.external.clear();
        self.review = None;
        self.approval = None;
        self.view.readiness = Readiness::default();
    }

    pub(crate) fn diagnostic_code(&self) -> SetupCode {
        if self.view.notice.is_some() || self.view.incomplete {
            return SetupCode::NeedsAttention;
        }
        if self.view.readiness.confirmed {
            return SetupCode::Confirmed;
        }
        if self.selected.is_some() {
            return SetupCode::Selected;
        }
        SetupCode::Unconfigured
    }

    pub(crate) fn associated(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|selection| selection.associated)
    }

    pub(crate) fn check_approval(&mut self) {
        if self.approval.is_some() {
            self.inspect(false);
            if self.approval.is_none() {
                self.renew();
            }
        }
    }

    pub(crate) fn content(&self) -> Option<PathBuf> {
        self.view.selected.as_ref().map(|path| path.join("content"))
    }

    pub(crate) fn revalidate(&mut self) -> bool {
        if self.selected.as_ref().is_some_and(|s| !s.current()) {
            self.replace(None);
            self.view.notice = Some("Installation missing or replaced. Discover and select again.");
            self.renew();
            return false;
        }
        true
    }

    pub(crate) fn refresh(&mut self) {
        self.renew();
        self.revalidate();
        self.inspect(false);
    }

    pub(crate) fn apply(&mut self, request: Request) -> Result<(), Error> {
        if request.revision != self.view.revision {
            return Err(Error::Stale);
        }
        self.renew();
        self.view.notice = None;
        if !self.revalidate() {
            return Ok(());
        }
        let mut confirm = false;
        match request.action {
            Action::Discover {} => {
                self.discover();
                self.choose_single();
            }
            Action::Manual { path } => self.select(path.into(), false),
            Action::Select { index } => {
                let path = self
                    .view
                    .candidates
                    .get(index)
                    .ok_or(Error::InvalidRequest)?;
                self.select(path.clone(), true);
            }
            Action::Library { index } => {
                let path = self
                    .view
                    .libraries
                    .get(index)
                    .ok_or(Error::InvalidRequest)?;
                if fs::canonicalize(path).ok().as_ref() != Some(path) {
                    self.view.notice = Some("Use the canonical game folder for this library.");
                } else {
                    self.libraries.push(path.clone());
                    self.discover();
                    self.choose_single();
                }
            }
            Action::Inspect {} => {
                let path = self
                    .view
                    .readiness
                    .pending_root
                    .clone()
                    .ok_or(Error::InvalidRequest)?;
                self.external.push(path);
            }
            Action::Confirm {} => {
                if self.review.is_none() || self.view.readiness.confirmed {
                    return Err(Error::Stale);
                }
                confirm = true;
            }
        }
        self.inspect(confirm);
        if confirm && self.view.readiness.confirmed && self.view.saved {
            if let Some(selected) = self.selected.as_mut() {
                if let Some(library) = selected.library() {
                    let inspection =
                        Native.inspect_configuration(&selected.path, library, &self.external);
                    if inspection.mutation(self.approval.as_ref()) == MutationReadiness::Confirmed {
                        selected.destination = Destination::inspect(&inspection);
                        if selected.destination.is_none()
                            || !serde_json::to_vec(selected)
                                .is_ok_and(|bytes| settings::save(&self.locations, &bytes).is_ok())
                        {
                            self.view.notice=Some("Confirmation applies only to this session. Check cfg and settings permissions.");
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn confirmed_directory(&self, directory: &Path) -> bool {
        let Some(selected) = &self.selected else {
            return false;
        };
        let Some(library) = selected.library() else {
            return false;
        };
        let inspection = Native.inspect_configuration(&selected.path, library, &self.external);
        if selected
            .destination
            .as_ref()
            .is_some_and(|d| Destination::inspect(&inspection).as_ref() != Some(d))
        {
            return false;
        }
        inspection.mutation(self.approval.as_ref()) == MutationReadiness::Confirmed
            && inspection
                .configuration()
                .is_ok_and(|config| config.directory.join("cfg") == directory)
    }

    fn inspect(&mut self, confirm: bool) {
        let review = self.review.take();
        let mut prior = self.approval.take();
        self.view.readiness = Readiness::default();
        let Some(selected) = &self.selected else {
            return;
        };
        let state = &mut self.view.readiness;
        let Some(library) = selected.library() else {
            state.guidance =
                Some("Manual installation. Discover its Steam library to check Proton.");
            return;
        };
        let inspection = Native.inspect_configuration(&selected.path, library, &self.external);
        if confirm {
            prior = review.and_then(|review| review.confirm().ok());
        }
        let unchanged = inspection.mutation(prior.as_ref()) == MutationReadiness::Confirmed
            && (confirm
                || selected
                    .destination
                    .as_ref()
                    .is_none_or(|d| Destination::inspect(&inspection).as_ref() == Some(d)));
        if prior.is_some() && !unchanged {
            self.view.notice = Some("Destination changed. Review again before confirming.");
        }
        state.prefix_version = inspection.prefix_version.clone();
        match inspection.configuration() {
            Ok(config) if visible(&config.directory) && visible(&config.documents) => {
                state.documents = Some(config.documents.clone());
                state.destination = Some(config.directory.clone());
                state.confirmed = unchanged;
                if unchanged {
                    self.approval = prior;
                } else {
                    self.review = Some(inspection);
                }
            }
            Err(error) => {
                state.pending_root = inspection.pending_root.clone().filter(|path| visible(path));
                state.guidance = Some(guidance(error));
            }
            _ => {
                state.guidance = Some("Cannot display this destination safely. Check folder names.")
            }
        }
    }
}

fn guidance(error: &ConfigurationError) -> &'static str {
    use ConfigurationError::*;
    match error {
        MissingPrefix => "Proton prefix missing. Initialize it in Steam, then check again.",
        MissingUser | MissingDocuments => "Check that the Proton user has a Documents folder.",
        AmbiguousUsers => "Several users have Documents. Verify the intended user in Proton.",
        MissingConfiguration => "Check for the Assetto Corsa folder inside Documents.",
        OutsideApprovedRoots => "Documents or configuration points outside approved folders. Verify the link and its absolute target.",
        LinkCycle | TooManyLinks => "Check Documents links for cycles or excessive redirects.",
        _ => "Check the Steam manifest, prefix layout and directory permissions.",
    }
}

#[cfg(test)]
mod tests;
