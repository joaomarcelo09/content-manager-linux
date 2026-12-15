pub trait ContentIndexer {
    fn index(&self) -> ContentIndex;
}

#[derive(Debug, PartialEq, Eq)]
pub struct ContentIndex {
    pub cars: Vec<Car>,
    pub tracks: Vec<Track>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CarId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SkinId {
    pub car: CarId,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrackId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LayoutId {
    pub track: TrackId,
    pub kind: LayoutKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LayoutKind {
    Default,
    Named(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Car {
    pub id: CarId,
    pub name: String,
    pub skins: Vec<Skin>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Skin {
    pub id: SkinId,
    pub name: String,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Track {
    pub id: TrackId,
    pub name: String,
    pub layouts: Vec<Layout>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub id: LayoutId,
    pub name: String,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Warning {
    pub source: Source,
    pub problem: Problem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Cars,
    Tracks,
    Skins,
    Layouts,
    Metadata,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    Missing,
    Inaccessible,
    UnsafePath,
    InvalidFileType,
    Malformed,
    TooLarge,
    TooDeep,
    MissingName,
}
