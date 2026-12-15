pub mod diagnostics;
pub mod settings;

use cm_domain::{LocationProvider, Locations, MissingHome};
use std::path::PathBuf;

pub struct Xdg;

impl LocationProvider for Xdg {
    fn locations(&self) -> Result<Locations, MissingHome> {
        resolve(|key| std::env::var_os(key).map(PathBuf::from))
    }
}

fn resolve(read: impl Fn(&str) -> Option<PathBuf>) -> Result<Locations, MissingHome> {
    let absolute = |key| read(key).filter(|path| path.is_absolute());
    let location = |key, fallback: &str| {
        absolute(key)
            .or_else(|| absolute("HOME").map(|home| home.join(fallback)))
            .map(|base| base.join("content-manager-linux"))
            .ok_or(MissingHome)
    };
    Ok(Locations {
        config: location("XDG_CONFIG_HOME", ".config")?,
        data: location("XDG_DATA_HOME", ".local/share")?,
        cache: location("XDG_CACHE_HOME", ".cache")?,
        state: location("XDG_STATE_HOME", ".local/state")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_roots_need_no_home() {
        let paths = resolve(|key| {
            key.starts_with("XDG_")
                .then(|| PathBuf::from("/box").join(key))
        })
        .unwrap();
        assert_eq!(
            paths,
            Locations {
                config: "/box/XDG_CONFIG_HOME/content-manager-linux".into(),
                data: "/box/XDG_DATA_HOME/content-manager-linux".into(),
                cache: "/box/XDG_CACHE_HOME/content-manager-linux".into(),
                state: "/box/XDG_STATE_HOME/content-manager-linux".into(),
            }
        );
    }

    #[test]
    fn relative_roots_fall_back_only_to_absolute_home() {
        let paths = resolve(|key| Some(if key == "HOME" { "/box" } else { "." }.into())).unwrap();
        let expected = PathBuf::from("/box/.local/share/content-manager-linux");
        assert_eq!(paths.data, expected);
        assert_eq!(resolve(|_| Some(".".into())), Err(MissingHome));
    }
}
