mod cache;
pub(crate) mod files;
mod metadata;
pub mod preview;
pub mod scan;

use cm_domain::content::{
    Car, CarId, ContentIndex, ContentIndexer, Layout, LayoutId, LayoutKind, Problem, Skin, SkinId,
    Source, Track, TrackId, Warning,
};
use cm_domain::{AssettoCorsa, Integration};
use files::Directory;
use metadata::{display, read};
use std::path::Path;

pub struct Unconfigured;

impl AssettoCorsa for Unconfigured {
    fn integration(&self) -> Integration {
        Integration::NotConfigured
    }
}

pub struct ContentRoot {
    root: Directory,
    cars: Directory,
    tracks: Directory,
}

impl ContentRoot {
    pub fn open(path: &Path) -> Result<Self, Problem> {
        let root = Directory::root(path)?;
        Ok(Self {
            cars: root.directory("cars")?,
            tracks: root.directory("tracks")?,
            root,
        })
    }

    fn identity(&self) -> Result<[(u64, u64); 3], Problem> {
        Ok([
            self.root.identity()?,
            self.cars.identity()?,
            self.tracks.identity()?,
        ])
    }

    fn traverse(&self, step: &mut dyn FnMut() -> bool) -> (ContentIndex, bool) {
        let mut warnings = Vec::new();
        let (cars, cars_ok) = self.cars.children(Source::Cars, &mut warnings, step, car);
        let (tracks, tracks_ok) = self
            .tracks
            .children(Source::Tracks, &mut warnings, step, track);
        let index = ContentIndex {
            cars,
            tracks,
            warnings,
        };
        (index, cars_ok && tracks_ok)
    }
}

impl ContentIndexer for ContentRoot {
    fn index(&self) -> ContentIndex {
        self.traverse(&mut || true).0
    }
}

fn car(folder: String, dir: Directory, step: &mut dyn FnMut() -> bool) -> Car {
    let mut warnings = Vec::new();
    let metadata = dir
        .directory("ui")
        .and_then(|ui| read(&ui, "ui_car.json", "name"));
    let name = display(metadata, &folder, &mut warnings);
    let id = CarId(folder);
    let skins = match dir.directory("skins") {
        Ok(root) => {
            root.children(Source::Skins, &mut warnings, step, |folder, dir, _| {
                skin(&id, folder, dir)
            })
            .0
        }
        Err(Problem::Missing) => Vec::new(),
        Err(problem) => {
            warnings.push(Warning {
                source: Source::Skins,
                problem,
            });
            Vec::new()
        }
    };
    Car {
        id,
        name,
        skins,
        warnings,
    }
}

fn skin(car: &CarId, folder: String, dir: Directory) -> Skin {
    let mut warnings = Vec::new();
    let metadata = read(&dir, "ui_skin.json", "skinname");
    Skin {
        name: display(metadata, &folder, &mut warnings),
        id: SkinId {
            car: car.clone(),
            folder,
        },
        warnings,
    }
}

fn layout(track: &TrackId, kind: LayoutKind, metadata: Result<String, Problem>) -> Layout {
    let mut warnings = Vec::new();
    let fallback = match &kind {
        LayoutKind::Default => &track.0,
        LayoutKind::Named(folder) => folder,
    };
    Layout {
        name: display(metadata, fallback, &mut warnings),
        id: LayoutId {
            track: track.clone(),
            kind,
        },
        warnings,
    }
}

fn track(folder: String, dir: Directory, step: &mut dyn FnMut() -> bool) -> Track {
    let id = TrackId(folder);
    let mut warnings = Vec::new();
    let mut layouts = Vec::new();
    let metadata = match dir.directory("ui") {
        Ok(ui) => {
            let (named, _) = ui.children(Source::Layouts, &mut warnings, step, |folder, dir, _| {
                let metadata = read(&dir, "ui_track.json", "name");
                layout(&id, LayoutKind::Named(folder), metadata)
            });
            layouts = named;
            read(&ui, "ui_track.json", "name")
        }
        Err(problem) => Err(problem),
    };
    let name = metadata.as_ref().unwrap_or(&id.0).clone();
    if layouts.is_empty() || metadata != Err(Problem::Missing) {
        layouts.insert(0, layout(&id, LayoutKind::Default, metadata));
    }
    Track {
        id,
        name,
        layouts,
        warnings,
    }
}
