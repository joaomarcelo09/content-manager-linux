mod codec;
mod pool;

use super::files::Directory;
use super::ContentRoot;
use cm_domain::content::{CarId, ContentIndex, LayoutId, LayoutKind, Problem, SkinId, TrackId};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

const MAX_INPUT: u64 = 16 * 1024 * 1024;
const CACHE_ENTRIES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Car(CarId),
    Skin(SkinId),
    Track(TrackId),
    Layout(LayoutId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Thumbnail(Arc<[u8]>),
    Missing,
    Invalid,
    Busy,
}

struct Entry {
    digest: [u8; 32],
    png: Arc<[u8]>,
}

struct Installation {
    path: PathBuf,
    root: ContentRoot,
    cache: Mutex<VecDeque<Entry>>,
}

pub struct Previews {
    index: Arc<ContentIndex>,
    installation: Arc<Installation>,
    workers: &'static pool::Pool,
}

impl Previews {
    pub fn new(content: &Path, index: Arc<ContentIndex>) -> Result<Self, Problem> {
        let root = ContentRoot::open(content)?;
        Ok(Self {
            index,
            installation: Arc::new(Installation {
                path: content.to_owned(),
                root,
                cache: Mutex::default(),
            }),
            workers: pool::shared().map_err(|_| Problem::Inaccessible)?,
        })
    }

    pub fn request(&self, item: &Item) -> mpsc::Receiver<Outcome> {
        let (send, receive) = mpsc::sync_channel(1);
        if !item.indexed(&self.index) {
            let _ = send.send(Outcome::Invalid);
            return receive;
        }
        let installation = self.installation.clone();
        let item = item.clone();
        let reply = send.clone();
        let accepted = self.workers.submit(move || {
            let result = std::panic::catch_unwind(|| installation.load(&item));
            let outcome = match result {
                Ok(Ok(png)) => Outcome::Thumbnail(png),
                Ok(Err(Problem::Missing)) => Outcome::Missing,
                _ => Outcome::Invalid,
            };
            let _ = reply.send(outcome);
        });
        if !accepted {
            let _ = send.send(Outcome::Busy);
        }
        receive
    }
}

impl Item {
    fn indexed(&self, index: &ContentIndex) -> bool {
        match self {
            Self::Car(id) => index.cars.iter().any(|car| car.id == *id),
            Self::Skin(id) => index
                .cars
                .iter()
                .any(|car| car.id == id.car && car.skins.iter().any(|skin| skin.id == *id)),
            Self::Track(id) => index.tracks.iter().any(|track| track.id == *id),
            Self::Layout(id) => index.tracks.iter().any(|track| {
                track.id == id.track && track.layouts.iter().any(|layout| layout.id == *id)
            }),
        }
    }

    fn source(&self, root: &ContentRoot) -> Result<(File, codec::Format), Problem> {
        match self {
            Self::Car(id) => {
                let ui = root.cars.directory(&id.0)?.directory("ui")?;
                match ui.regular("badge.png") {
                    Ok(file) => Ok((file, codec::Format::Png)),
                    Err(Problem::Missing) => candidate(ui),
                    Err(error) => Err(error),
                }
            }
            Self::Skin(id) => {
                let skins = root.cars.directory(&id.car.0)?.directory("skins")?;
                candidate(skins.directory(&id.folder)?)
            }
            Self::Track(id) => candidate(root.tracks.directory(&id.0)?.directory("ui")?),
            Self::Layout(id) => {
                let ui = root.tracks.directory(&id.track.0)?.directory("ui")?;
                match &id.kind {
                    LayoutKind::Default => candidate(ui),
                    LayoutKind::Named(name) => candidate(ui.directory(name)?),
                }
            }
        }
    }
}

fn candidate(dir: Directory) -> Result<(File, codec::Format), Problem> {
    for (name, format) in [
        ("preview.png", codec::Format::Png),
        ("preview.jpg", codec::Format::Jpeg),
        ("preview.jpeg", codec::Format::Jpeg),
    ] {
        match dir.regular(name) {
            Ok(file) => return Ok((file, format)),
            Err(Problem::Missing) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(Problem::Missing)
}

impl Installation {
    fn load(&self, item: &Item) -> Result<Arc<[u8]>, Problem> {
        let current = ContentRoot::open(&self.path).map_err(|_| Problem::UnsafePath)?;
        if current.identity()? != self.root.identity()? {
            return Err(Problem::UnsafePath);
        }
        let (file, format) = item.source(&self.root)?;
        let bytes = read(file).map_err(|_| Problem::Malformed)?;
        let digest: [u8; 32] = Sha256::new()
            .chain_update([format as u8])
            .chain_update(&bytes)
            .finalize()
            .into();
        {
            let cache = self.cache.lock().unwrap();
            if let Some(entry) = cache.iter().find(|entry| entry.digest == digest) {
                return Ok(entry.png.clone());
            }
        }
        let png: Arc<[u8]> = codec::thumbnail(&bytes, format)
            .ok_or(Problem::Malformed)?
            .into();
        let mut cache = self.cache.lock().unwrap();
        if cache.len() == CACHE_ENTRIES {
            cache.pop_front();
        }
        cache.push_back(Entry {
            digest,
            png: png.clone(),
        });
        Ok(png)
    }
}

fn read(file: File) -> io::Result<Vec<u8>> {
    let size = file.metadata()?.len();
    if size == 0 || size > MAX_INPUT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size as usize];
    let mut input = file;
    input.read_exact(&mut bytes)?;
    if input.read(&mut [0])? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}
