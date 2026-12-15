use super::*;

#[test]
fn requires_exact_simulation_opt_in_and_redacts_rejections() {
    for args in [
        vec![],
        vec!["match"],
        vec!["--simulate"],
        vec!["--simulate", "/untrusted/example"],
        vec!["--simulate", "match", "--extra"],
        vec!["--simulate", "../match"],
    ] {
        let reason = parse(args.into_iter().map(OsString::from)).unwrap_err();
        assert_eq!(format!("{reason:?}"), "InvalidInput");
    }
    assert_eq!(parse(["--real".into()]), Err(Stop::RealUnavailable));
    assert_eq!(
        parse(["--simulate".into(), "match".into()]),
        Ok(Scenario::Match)
    );
}

#[test]
fn missing_inputs_and_backup_failure_stop_before_dispatch() {
    for (scenario, reason) in [
        (Scenario::Missing, Stop::MissingPrerequisite),
        (Scenario::NoBaseline, Stop::MissingBaseline),
        (Scenario::BackupFailure, Stop::BackupFailed),
    ] {
        let report = simulate(scenario);
        assert_eq!(report.outcome, Err(reason));
        assert!(report.records.is_empty());
        assert_eq!(report.recovery, Ok(false));
    }
}

#[test]
fn stops_at_the_highest_supported_simulated_level_and_restores() {
    for (scenario, level, reason) in [
        (Scenario::Rejected, Level::E0, Stop::Rejected),
        (Scenario::Timeout, Level::E1, Stop::Timeout),
        (Scenario::Activation, Level::E1, Stop::InsufficientEvidence),
        (Scenario::GameOnly, Level::E2, Stop::InsufficientEvidence),
        (Scenario::Mismatch, Level::E2, Stop::Mismatch),
        (Scenario::Reselected, Level::E2, Stop::ManualReselection),
    ] {
        let report = simulate(scenario);
        assert_eq!(report.outcome, Err(reason));
        assert_eq!(report.records.len(), 1);
        assert_eq!(report.records[0].level, level);
        assert_eq!(report.recovery, Ok(true));
    }
}

#[test]
fn stale_previous_selection_cannot_confirm_b() {
    let report = simulate(Scenario::Stale);
    assert_eq!(report.outcome, Err(Stop::Stale));
    assert_eq!(report.records[0].level, Level::E3);
    assert_eq!(report.records[1].level, Level::E2);
    assert_eq!(report.records[1].seen, Some(A));
    assert_eq!(report.recovery, Ok(true));
}

#[test]
fn baseline_is_stale_even_after_a() {
    let mut evidence = Evidence {
        request: B,
        level: Level::E1,
        source: Source::Automated,
        seen: None,
    };
    let observation = Observation::InGame {
        practice: PRIOR,
        reselected: false,
        source: Source::Automated,
    };
    assert_eq!(evidence.confirm(observation, A), Err(Stop::Stale));
    assert_eq!(evidence.level, Level::E2);
    assert_eq!(evidence.source, Source::Automated);
}

#[test]
fn both_distinct_requests_must_match_and_recovery_is_independent() {
    let report = simulate(Scenario::Match);
    assert_eq!(report.outcome, Ok(()));
    assert_eq!(report.records.len(), 2);
    for (record, request) in report.records.iter().zip([A, B]) {
        assert_eq!(record.request, request);
        assert_eq!(record.seen, Some(request));
        assert_eq!(record.level, Level::E3);
        assert_eq!(record.source, Source::Human);
    }
    assert_eq!(report.recovery, Ok(true));
    assert_eq!(simulate(Scenario::Conflict).recovery, Err(Stop::Conflict));
}
