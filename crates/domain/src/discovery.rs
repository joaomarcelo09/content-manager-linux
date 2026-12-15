use std::path::{Path, PathBuf};

pub trait SteamDiscovery {
    fn discover(&self, roots: &[PathBuf], approved_libraries: &[PathBuf]) -> Discovery;
    fn validate_manual(&self, installation: &Path) -> Result<PathBuf, DiscoveryError>;
}

#[derive(Default)]
pub struct Discovery {
    pub candidates: Vec<PathBuf>,
    pub pending_libraries: Vec<PathBuf>,
    pub issues: Vec<DiscoveryIssue>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DiscoveryIssue {
    pub root: usize,
    pub source: DiscoverySource,
    pub error: DiscoveryError,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DiscoverySource {
    SteamRoot,
    LibraryFolders,
    Library(u32),
    Manifest(u32),
    Installation(u32),
}

#[derive(Debug, PartialEq, Eq)]
pub enum DiscoveryError {
    Missing,
    Inaccessible,
    UnsafePath,
    InvalidFileType,
    TooLarge,
    TooDeep,
    TooManyEntries,
    Malformed,
    WrongAppId,
    ApprovalRequired,
}
