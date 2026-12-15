use crate::discovery::DiscoveryError;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub enum Compatibility {
    Unknown,
    Confirmed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigurationError {
    Unassociated,
    MissingPrefix,
    MissingUser,
    AmbiguousUsers,
    MissingDocuments,
    MissingConfiguration,
    OutsideApprovedRoots,
    LinkCycle,
    TooManyLinks,
    Inspection(DiscoveryError),
}

impl From<DiscoveryError> for ConfigurationError {
    fn from(error: DiscoveryError) -> Self {
        Self::Inspection(error)
    }
}

impl ConfigurationError {
    pub fn guidance(&self) -> Option<&'static str> {
        match self {
            Self::MissingPrefix => Some(
                "Start Assetto Corsa once through Steam to initialize Proton, then inspect again.",
            ),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Configuration {
    pub installation: PathBuf,
    pub prefix: PathBuf,
    pub documents: PathBuf,
    pub directory: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MutationReadiness {
    Blocked,
    ConsentRequired,
    Confirmed,
}
