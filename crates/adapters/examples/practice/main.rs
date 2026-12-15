mod fixture;

#[cfg(test)]
mod tests;

use fixture::Fixture;
use std::ffi::OsString;
use std::process::ExitCode;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    Match,
    Missing,
    NoBaseline,
    Rejected,
    Timeout,
    Activation,
    GameOnly,
    Stale,
    Mismatch,
    Reselected,
    BackupFailure,
    Conflict,
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Scenario, Stop> {
    let mut args = args.into_iter();
    let mode = args.next().ok_or(Stop::InvalidInput)?;
    if mode == "--real" {
        return Err(Stop::RealUnavailable);
    }
    let scenario = args.next().ok_or(Stop::InvalidInput)?;
    if mode != "--simulate" || args.next().is_some() {
        return Err(Stop::InvalidInput);
    }
    match scenario.to_str() {
        Some("match") => Ok(Scenario::Match),
        Some("no-baseline") => Ok(Scenario::NoBaseline),
        Some("missing") => Ok(Scenario::Missing),
        Some("rejected") => Ok(Scenario::Rejected),
        Some("timeout") => Ok(Scenario::Timeout),
        Some("game-only") => Ok(Scenario::GameOnly),
        Some("activation") => Ok(Scenario::Activation),
        Some("stale") => Ok(Scenario::Stale),
        Some("mismatch") => Ok(Scenario::Mismatch),
        Some("reselected") => Ok(Scenario::Reselected),
        Some("backup-failure") => Ok(Scenario::BackupFailure),
        Some("conflict") => Ok(Scenario::Conflict),
        _ => Err(Stop::InvalidInput),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Practice {
    car: u8,
    track: u8,
    layout: u8,
}

impl Practice {
    const fn sample(id: u8) -> Self {
        Self {
            car: id,
            track: id,
            layout: id,
        }
    }
}

const PRIOR: Practice = Practice::sample(0);
const A: Practice = Practice::sample(1);
const B: Practice = Practice::sample(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    InvalidInput,
    RealUnavailable,
    InvalidTarget,
    MissingBaseline,
    MissingPrerequisite,
    BackupFailed,
    Conflict,
    Rejected,
    Timeout,
    InsufficientEvidence,
    ManualReselection,
    Stale,
    Mismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    E0,
    E1,
    E2,
    E3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Automated,
    Human,
}

enum Observation {
    Activated,
    TimedOut,
    GameOnly,
    InGame {
        practice: Practice,
        reselected: bool,
        source: Source,
    },
}

trait Invocation {
    fn validate(&self) -> Result<(), Stop>;
    fn dispatch(&mut self, config: &Fixture) -> Result<(), Stop>;
}

trait Observer {
    fn observe(&self) -> Observation;
}

struct Fake {
    scenario: Scenario,
    selected: Option<Practice>,
}

impl Invocation for Fake {
    fn validate(&self) -> Result<(), Stop> {
        if self.scenario == Scenario::Missing {
            return Err(Stop::MissingPrerequisite);
        }
        Ok(())
    }

    fn dispatch(&mut self, config: &Fixture) -> Result<(), Stop> {
        if self.scenario == Scenario::Rejected {
            return Err(Stop::Rejected);
        }
        self.selected = Some(config.read()?);
        Ok(())
    }
}

impl Observer for Fake {
    fn observe(&self) -> Observation {
        let Some(mut practice) = self.selected else {
            return Observation::Activated;
        };
        match self.scenario {
            Scenario::Timeout => return Observation::TimedOut,
            Scenario::GameOnly => return Observation::GameOnly,
            Scenario::Activation => return Observation::Activated,
            Scenario::Stale if practice == B => practice = A,
            Scenario::Mismatch => practice.layout = B.layout,
            _ => {}
        }
        Observation::InGame {
            practice,
            reselected: self.scenario == Scenario::Reselected,
            source: Source::Human,
        }
    }
}

#[derive(Debug)]
struct Evidence {
    request: Practice,
    level: Level,
    source: Source,
    seen: Option<Practice>,
}

impl Evidence {
    fn confirm(&mut self, observation: Observation, prior: Practice) -> Result<(), Stop> {
        let (practice, reselected, source) = match observation {
            Observation::Activated => return Err(Stop::InsufficientEvidence),
            Observation::TimedOut => return Err(Stop::Timeout),
            Observation::GameOnly => {
                self.level = Level::E2;
                return Err(Stop::InsufficientEvidence);
            }
            Observation::InGame {
                practice,
                reselected,
                source,
            } => (practice, reselected, source),
        };
        self.level = Level::E2;
        self.source = source;
        self.seen = Some(practice);
        if reselected {
            return Err(Stop::ManualReselection);
        }
        if practice == PRIOR || practice == prior {
            return Err(Stop::Stale);
        }
        if practice != self.request {
            return Err(Stop::Mismatch);
        }
        self.level = Level::E3;
        Ok(())
    }
}

fn experiment(
    config: &mut Fixture,
    launcher: &mut (impl Invocation + Observer),
    records: &mut Vec<Evidence>,
) -> Result<(), Stop> {
    launcher.validate()?;
    let mut prior = config.read()?;
    if prior != PRIOR || [A, B].contains(&prior) || A == B {
        return Err(Stop::InvalidTarget);
    }
    config.backup()?;
    for request in [A, B] {
        config.stage(request)?;
        let mut evidence = Evidence {
            request,
            level: Level::E0,
            source: Source::Automated,
            seen: None,
        };
        let result = launcher.dispatch(config).and_then(|()| {
            evidence.level = Level::E1;
            evidence.confirm(launcher.observe(), prior)
        });
        records.push(evidence);
        result?;
        prior = request;
    }
    Ok(())
}

#[derive(Debug)]
struct Report {
    records: Vec<Evidence>,
    outcome: Result<(), Stop>,
    recovery: Result<bool, Stop>,
}

fn simulate(scenario: Scenario) -> Report {
    let mut config = Fixture::new(scenario);
    let mut launcher = Fake {
        scenario,
        selected: None,
    };
    let mut records = Vec::new();
    let outcome = experiment(&mut config, &mut launcher, &mut records);
    if scenario == Scenario::Conflict {
        config.replace();
    }
    let recovery = config.restore();
    Report {
        records,
        outcome,
        recovery,
    }
}

const HEADER: &str = "simulation=true actual_evidence=none G01=pending tool=fake target=244210";

fn main() -> ExitCode {
    let start = Instant::now();
    println!("{HEADER}");
    let scenario = match parse(std::env::args_os().skip(1)) {
        Ok(scenario) => scenario,
        Err(reason) => {
            println!("stop={reason:?} elapsed={:?}", start.elapsed());
            return ExitCode::FAILURE;
        }
    };
    let report = simulate(scenario);
    println!("scenario={scenario:?}");
    if !report.records.is_empty() {
        println!("fixture_prior={PRIOR:?}");
    }
    for record in report.records {
        println!("simulated={record:?}");
    }
    let outcome = report.outcome.and(report.recovery);
    println!("experiment={outcome:?} restored={:?}", report.recovery);
    println!("elapsed={:?}", start.elapsed());
    if outcome == Ok(true) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
