use super::{Practice, Scenario, Stop, A, B, PRIOR};
use cm_adapters::{ac, steam};
use cm_domain::{status, Integration, LocationProvider, Locations, MissingHome};
use std::path::PathBuf;

struct Roots {
    config: PathBuf,
}

impl LocationProvider for Roots {
    fn locations(&self) -> Result<Locations, MissingHome> {
        if self.config.as_os_str() != "/box/config" {
            return Err(MissingHome);
        }
        Ok(Locations {
            config: self.config.clone(),
            data: "/box/data".into(),
            cache: "/box/cache".into(),
            state: "/box/state".into(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    identity: u64,
    revision: u64,
    selection: Option<Practice>,
}

pub(super) struct Fixture {
    roots: Roots,
    current: Entry,
    expected: Entry,
    backup: Option<Entry>,
    scenario: Scenario,
}

impl Fixture {
    pub(super) fn new(scenario: Scenario) -> Self {
        let current = Entry {
            identity: 1,
            revision: 0,
            selection: (scenario != Scenario::NoBaseline).then_some(PRIOR),
        };
        Self {
            roots: Roots {
                config: "/box/config".into(),
            },
            current,
            expected: current,
            backup: None,
            scenario,
        }
    }

    pub(super) fn read(&self) -> Result<Practice, Stop> {
        let state = status(&self.roots, &steam::Unconfigured, &ac::Unconfigured)
            .map_err(|_| Stop::InvalidTarget)?;
        if state.steam != Integration::NotConfigured || state.game != Integration::NotConfigured {
            return Err(Stop::InvalidTarget);
        }
        if self.current != self.expected {
            return Err(Stop::Conflict);
        }
        self.current.selection.ok_or(Stop::MissingBaseline)
    }

    pub(super) fn backup(&mut self) -> Result<(), Stop> {
        let unavailable = self.backup.is_some() || self.scenario == Scenario::BackupFailure;
        if self.read()? != PRIOR || unavailable {
            return Err(Stop::BackupFailed);
        }
        self.backup = Some(self.current);
        Ok(())
    }

    pub(super) fn stage(&mut self, request: Practice) -> Result<(), Stop> {
        let prior = self.read()?;
        if self.backup.is_none() {
            return Err(Stop::BackupFailed);
        }
        if !matches!((prior, request), (PRIOR, A) | (A, B)) {
            return Err(Stop::InvalidTarget);
        }
        self.expected.selection = Some(request);
        self.expected.revision += 1;
        self.current = self.expected;
        Ok(())
    }

    pub(super) fn restore(&mut self) -> Result<bool, Stop> {
        let Some(original) = self.backup else {
            return Ok(false);
        };
        self.read()?;
        self.current = original;
        self.expected = original;
        self.backup = None;
        Ok(true)
    }

    pub(super) fn replace(&mut self) {
        self.current.identity += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_virtual_root_is_allowed() {
        for path in ["config", "/box/config/../config", "/box/config/", "/other"] {
            let mut config = Fixture::new(Scenario::Match);
            config.roots.config = path.into();
            assert_eq!(config.backup(), Err(Stop::InvalidTarget));
            assert_eq!(config.current.selection, Some(PRIOR));
        }
    }

    #[test]
    fn backup_is_required_and_cannot_be_overwritten() {
        let mut config = Fixture::new(Scenario::BackupFailure);
        assert_eq!(config.backup(), Err(Stop::BackupFailed));
        assert_eq!(config.stage(A), Err(Stop::BackupFailed));
        assert_eq!(config.read(), Ok(PRIOR));
        assert_eq!(config.restore(), Ok(false));

        let mut config = Fixture::new(Scenario::Match);
        config.backup().unwrap();
        assert_eq!(config.backup(), Err(Stop::BackupFailed));
        assert_eq!(config.stage(B), Err(Stop::InvalidTarget));
        config.stage(A).unwrap();
        assert_eq!(config.stage(A), Err(Stop::InvalidTarget));
        assert_eq!(config.stage(Practice::sample(3)), Err(Stop::InvalidTarget));
        config.stage(B).unwrap();
        assert_eq!(config.restore(), Ok(true));
        assert_eq!(config.read(), Ok(PRIOR));
    }

    #[test]
    fn replacement_external_edit_and_revision_change_block_all_writes() {
        for change in 0..3 {
            let mut config = Fixture::new(Scenario::Match);
            config.backup().unwrap();
            config.stage(A).unwrap();
            match change {
                0 => config.replace(),
                1 => config.current.selection = Some(PRIOR),
                _ => config.current.revision += 1,
            }
            let external = config.current;
            assert_eq!(config.stage(B), Err(Stop::Conflict));
            assert_eq!(config.restore(), Err(Stop::Conflict));
            assert_eq!(config.current, external);
            assert_eq!(config.backup.unwrap().selection, Some(PRIOR));
        }
    }
}
