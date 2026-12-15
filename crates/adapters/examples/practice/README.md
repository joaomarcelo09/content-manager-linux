# Selected practice experiment

G01 is pending. This developer example runs a simulation only. It is separate from
the desktop build. It never reads the host configuration, spawns a process or
accepts an executable, path, identifier, launch option or free-form observation.
Even explicit `--real` requests fail. The app number in the report identifies
the intended experiment only.

## External verification

From the workspace with dependencies already available, run

```sh
cargo test --locked --offline -p cm-adapters --example practice
cargo run --locked --offline -p cm-adapters --example practice -- --simulate match
cargo run --locked --offline -p cm-adapters --example practice -- --simulate rejected
cargo run --locked --offline -p cm-adapters --example practice -- --simulate stale
cargo run --locked --offline -p cm-adapters --example practice -- --simulate conflict
```

Only `match` should exit successfully. Keep the entire stdout record, including
the simulation header, scenario, fixture selections, elapsed wall time and
recovery result. Human means a scripted human observation. Automated means the
fake adapter supplied the evidence. Neither is an actual observation. The
timeout is an injected event with no wait.

| Scenario                             | Highest simulated evidence and stop                                       |
| ------------------------------------ | ------------------------------------------------------------------------- |
| match                                | A and B reach E3, prior restored                                          |
| missing, no-baseline, backup-failure | No staging or dispatch                                                    |
| rejected                             | E0 validated, dispatch refused, prior restored                            |
| activation, timeout                  | E1 dispatched, no game observation                                        |
| game-only                            | E2 game seen, selection unknown                                           |
| mismatch, reselected                 | E2 wrong layout or manual intervention                                    |
| stale                                | A reaches E3, B sees A and stops at E2                                    |
| conflict                             | Both simulated matches followed by identity conflict, restoration refused |

The private in-memory fixture has a single exact virtual configuration root.
The candidate stages synthetic car, track and layout tuples 1 then 2 against
baseline 0. These numbers have no game format or launch semantics. The fake
reads the staged practice on dispatch. A verified baseline and a single backup
are required before staging. Stop at the first failure. Restore only while
identity, revision and contents still match the last expected entry. On conflict
leave the changed entry and backup untouched until the simulation is discarded.
No recovery data persists. This does not test filesystem race safety.

## Separate real gate

Before any real implementation, obtain separate authorization and evidence of
a native Steam 244210 invocation using its selected Proton, the supported way
to supply vanilla practice and the exact owned configuration targets, fields,
write timing, backup and recovery behavior. Establish a safe baseline and an
independent way to verify the running game and in-game selection. None of these
contracts has been established by the simulation.

A separately approved run must record conditions, tool and Proton selection,
duration, evidence source (human or automated), prior state, two deliberately
distinct requests and observations, and one safe failure. Require E0 validated
targets and prerequisites, E1 dispatch, E2 game observation and E3 in-game
practice with the requested car and track/layout for each request without
manual reselection. Compare both with baseline and each other. Steam activation
alone stops at E1. Stop on missing evidence, unavailable baseline, mismatch,
timeout or unsafe change. Never change options, drivers or tools. Record the
limitation and keep G01 pending if either selection or safe recovery is unproven.
