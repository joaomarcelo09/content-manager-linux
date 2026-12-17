pub mod configuration;
pub mod content;
pub mod discovery;
pub mod practice;

use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub struct Locations {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub state: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MissingHome;

pub trait LocationProvider {
    fn locations(&self) -> Result<Locations, MissingHome>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Integration {
    NotConfigured,
}

pub trait Steam {
    fn integration(&self) -> Integration;
}

pub trait AssettoCorsa {
    fn integration(&self) -> Integration;
}

#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    pub steam: Integration,
    pub game: Integration,
}

pub fn status(
    linux: &impl LocationProvider,
    steam: &impl Steam,
    game: &impl AssettoCorsa,
) -> Result<Status, MissingHome> {
    linux.locations()?;
    Ok(Status {
        steam: steam.integration(),
        game: game.integration(),
    })
}
