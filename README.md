# Content Manager Linux

An independent Arch Linux desktop shell for owners of Assetto Corsa (Steam app 244210).
Created by Joao Gomes with JG Factory.

The Linux desktop discovers native Steam installations and browses local content
offline. Online opens first. Use Settings → Current installation to choose a candidate, check additional Steam libraries
or validate an absolute game folder. Browsing remains read-only. Drive can start a selected Practice
and replace race.ini after review and confirmation. See [offline verification](LIBRARY-CHECKS.md) for isolated fixtures.

See [Online racing, mods and wheel settings](CHAMPIONSHIPS.md) for championship invitations, CSP installation, force feedback and LUT import.

The desktop starts maximized with the title bar and desktop panel visible. Press F11 or use the header button to switch between fullscreen and windowed views.

## Drive a Practice session

This local build targets the verified native Steam installation under
`~/.local/share/Steam`, AppID 244210, Steam Linux Runtime 4 and
`Proton-CachyOS Latest-x86_64_v3`. Use the default steamuser Documents
location and a physical configuration directory. The synthetic-library
feature disables Practice.

1. Run a vanilla single-car Practice with a default layout through Steam once.
   Exit normally. The app requires an existing UTF-8 race.ini with the verified
   single-player Practice fields.
2. In Steam → Assetto Corsa → Properties → General, use the following line
   if Launch Options is empty. Leave existing custom options alone.

   ```text
   PROTON_LOG=1 STEAM_COMPAT_LAUNCHER_SERVICE=proton %command%
   ```

   This enables Proton logging and allows local software to run commands in
   the game environment. Use it only on a trusted desktop. Remove the line
   and restart the game to disable the service. The app never edits Steam.

3. Select **Start AC launcher** in Drive to open Assetto Corsa through Steam. Online starts the launcher automatically when you choose **Join server**. Leave the official launcher at the menu. You can minimize it.
   In Settings, confirm the destination once and wait for the scan. In Drive, choose
   a car and skin, then a track with one default layout and select that layout.
4. In Drive, select 10 or 20 minutes and Clear or Mid Clear. Review Practice
   checks the launcher, prefix, content and configuration. Only Start Practice
   writes the five reviewed values and requests the simulator.
5. Verify the session in game and exit normally. Keep the settings only if
   the requested session loaded. Restore previous settings to return to the
   prior file. Cancellation leaves unresolved work pending.

### Recovery

The private directory `$XDG_STATE_HOME/content-manager-linux/practice-244210`
(default base `~/.local/state`) holds the journal and up to five completed
backups. The app offers the latest applicable restore. After interruption,
open the same installation. If prompted, review the destination in Settings. Wait for the
simulator to exit. If a backup is missing or the target has changed, preserve
the files and compare them manually. Never copy an older backup over a newer
configuration without review.

The guard coordinates instances sharing the state directory. Checks compare
file and directory identity, mode, modification time and SHA-256 before
atomic replacement. Another writer can still race the final check and rename.
Keep other editors closed. A system crash can leave an unpublished temporary
file beside the destination. Atomic replacement changes the inode and timestamps.
Unsupported metadata, ambiguous entries and symlinks block Drive.

## Local development

Use stable Rust, Node 22.12+ with npm, and the Arch Linux Tauri 2 development prerequisites
including a native toolchain, pkgconf, GTK 3 and WebKitGTK 4.1. Use the committed
lockfiles from the workspace root.

```sh
npm ci --ignore-scripts
npm run format:check
npm run lint
npm test
npm run build
npm run build:desktop
```

`npm run format` applies Prettier and rustfmt. Lint includes TypeScript and Clippy.
Tests run Vitest and the Rust workspace suites. The desktop build embeds the Vite
distribution and skips packaging. Use `npm run desktop` for development with a loopback
Vite server. A browser-only `npm run dev` has no native bridge and shows the retry state.

## Pull request checks

Use a disposable Ubuntu 24.04 runner with Node 24, npm, rustup and the Linux packages
listed in `.github/workflows/ci.yml`. Run these commands in Bash from a clean checkout
of the proposed changes. The temporary copy keeps build output and the intentional
failure outside the checkout.

```bash
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git ls-files -z | tar -cf - --null -T - | tar -xf - -C "$work"
cp --parents .github/workflows/ci.yml scripts/ci.sh scripts/test_ci.py "$work"
(
  cd "$work"
  rustup toolchain install stable --profile minimal --component rustfmt --component clippy
  /usr/bin/python3 scripts/test_ci.py
  bash scripts/ci.sh
)
```

For a negative check, continue in the same shell. The second run must exit 1 with
`Unverified fixtures directory` before installing dependencies.

```bash
(
  cd "$work"
  mkdir -p fixtures/invalid
  printf 'synthetic test data\n' > fixtures/invalid/sample.txt
  bash scripts/ci.sh
)
```

The checks use temporary home, XDG and scratch directories. The practice example
generates selections 0, 1 and 2 in memory under a virtual root. CI checks the fake
adapter's simulation header, match and restoration. It rejects a shared `fixtures/`
tree until a provenance check for those samples is added. The frontend build supplies
the assets for the locked custom-protocol desktop build. Neither build starts the app.

## Offline smoke check

In a disposable graphical Linux session without Steam, disable external networking
after building. Start the release binary from the workspace root in a fresh subshell.

```sh
(
  sandbox=$(mktemp -d) || exit 1
  export HOME="$sandbox"
  export XDG_CONFIG_HOME="$sandbox/config" XDG_CACHE_HOME="$sandbox/cache"
  export XDG_DATA_HOME="$sandbox/data" XDG_STATE_HOME="$sandbox/state"
  mkdir -p "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME"
  ./target/release/content-manager-linux
)
```

Keep the session display and runtime directory available. Discard the sandbox after
closing. Check that the embedded page starts with no external requests or dev server,
setup offers manual validation, no installation is selected and paths resolve. Check the
session network monitor for attempted outbound connections. Inspect the window at
1280×720, 1920×1080, 3440×1440 and 360×480 with reduced motion enabled. Confirm
readable text, vertical scrolling where needed and visible Tab focus. Activate Refresh
with Space and Enter and verify focus stays on the button. Check the alert and Retry
in browser-only mode and the keyboard recovery case in Vitest.

## Boundaries

- `cm-domain` owns the status and location contracts. `cm-adapters` separates Linux
  path resolution from the unconfigured Steam and game implementations. Absolute XDG
  roots take precedence over home defaults. Each gets a `content-manager-linux` suffix.
- The local main window can request status, setup changes, library scans, index
  data and thumbnails. Requests use version 1 and reject unknown fields. Setup
  shows the paths required for review. Errors exclude paths and native details.
  Only manual validation takes a path. Other setup actions use the current
  revision and backend-owned choices. Library notifications carry only the
  version and trigger a fresh read. Listeners detach when scanning stops.
- Use synthetic data only. Put shared samples in `fixtures/<adapter>/` and construct
  isolated roots in tests. Never include game assets, proprietary content, real Steam
  libraries, identifiers tied to people, personal paths, credentials or machine logs.

## Desktop setup

The first library request runs discovery off the UI thread. A sole valid candidate
is selected automatically on first run. With several candidates the user chooses.
Approve additional library roots individually. Manual validation works without a
manifest. Prefix inspection requires a discovered installation with a matching
manifest. Discover again checks installations and readiness. Refresh library also
revalidates the active selection and performs an explicit rescan.

Version 1 of `$XDG_CONFIG_HOME/content-manager-linux/installation.json` stores
the selected canonical installation, association flag and filesystem identities.
The fallback base is `$HOME/.config`. Reads are limited to 16 KiB. Writes replace
the file atomically in the app directory. Linked paths and unsafe files are refused.
If recovery is needed, explicitly choose a verified installation again. Browsing
can continue when saving fails. Startup rechecks the layout and identities.
Switching discards the previous scan, selection and approval. A warm start can
show cached results while the scanner validates the content.

For an absolute link outside approved roots, review its target before allowing
inspection. Confirm the resolved configuration directory separately. Permission to inspect external links lasts for one session. For native Proton directories the app saves the confirmed destination in installation.json and validates the installation, prefix, Documents, configuration directory and cfg identities on restart. Drive requires a separate review before Start. Recheck after changing
links. A different installation, prefix, Documents or destination identity requires
new confirmation. Escaping relative paths remain blocked.

## Native Steam discovery

The Rust backend can call `cm_adapters::steam::native_roots(home, data_home)`
with an absolute home and optional XDG data home. It derives the conventional
`.local/share/Steam`, `.steam/steam`, `.steam/root` and absolute XDG Steam paths
without reading the environment or disk. The desktop supplies the Linux locations.

Import `cm_domain::discovery::SteamDiscovery` to call
`Native.discover(&roots, &approved_libraries)`. Each supplied Steam root includes
its default library. Additional entries from `steamapps/libraryfolders.vdf`
require an exact caller-approved library root. Unapproved paths are returned in
`pending_libraries` without probing them. Treat them as untrusted input. Only expose paths needed for selection and approval. Issues identify the input root by zero-based index
and the failed stage by library number where applicable. A missing manifest
can simply mean the game is absent. Retain all canonical candidates for selection.

The Linux adapter trusts the resolved targets of caller-selected roots, including
Steam aliases. It requires procfs at `/proc/self/fd` to traverse pinned directories
and read regular files. Descendant symlinks are rejected. Revalidate selections
before later use because files can change after discovery.

Supported files are UTF-8 text KeyValues with one quoted section, quoted strings,
escaped quotes and backslashes, braces and `//` comments. Both numeric path strings
and numbered objects with a `path` field are supported. Limits are 16 MiB per file,
64 object levels, 262,144 fields and 1,024 top-level library list entries.
`appmanifest_244210.acf` must declare AppState appid 244210 and a single safe
`installdir` name beneath `steamapps/common`.

`Native.validate_manual(&installation)` accepts a selected game directory without
a manifest. Both flows require a readable regular `acs.exe` and directories
`content/cars` and `content/tracks`. These layout assumptions have only synthetic
fixtures. They do not establish binary authenticity, ownership or launch readiness.

## Proton inspection

Call `Native.inspect_configuration(&installation, &library, &approved_destinations)`
with the selected canonical game path, its explicitly approved canonical library
and any additional canonical directories approved for inspection. The adapter
checks the library's 244210 manifest and game layout again. A manual selection
alone establishes no association. Keep discovery results for browsing even if
inspection fails. Once revalidated, `browsable_installation` remains available
through prefix, permission and configuration failures.

The supported synthetic layout is `steamapps/compatdata/244210/pfx/drive_c/users`
with exactly one direct player directory containing a `Documents` entry. The shared
`Public` folder is excluded. Library,
prefix and user directories must be physical directories. The optional UTF-8
`244210/version` marker (up to 256 bytes) is a prefix hint. It cannot establish
Steam's current tool selection, so compatibility stays unknown and inspection
does not establish launch readiness.

`Documents` and its `Assetto Corsa` directory may use relative or absolute
symlinks. Both resolutions share 32 hops. Absolute targets must start inside
the prefix or an approved destination. Relative traversal must stay within
these roots at every step. Use a canonical external root for relocated
Documents. Inspection requires read and search access and checks write access
on the final directory without creating anything.

Show the resolved paths from `configuration()` before explicit user consent.
Only then call `confirm()` and retain its opaque, process-local result. Call
`mutation(Some(&confirmation))` on a fresh inspection to check the paths and
directory identities. Open handles pin the game, prefix, Documents and
configuration directories against inode reuse. Discard stale confirmations.
This is a read-only readiness check. It neither performs writes nor guarantees
that paths will stay unchanged after inspection.

## Synthetic backend indexing probe

Use one `cm_adapters::ac::scan::Scanner::new(content, &locations)` per active
installation, passing the absolute content directory and the app locations from
`linux::Xdg`. One worker handles one scan and retains only the newest pending
request. `startup()` offers a provisional `Event::Cached` before revalidation.
`rescan()` skips cache reads. Each returns an `Operation` with an opaque process-wide
ID and separate bounded progress and event receivers. Consume only the current
ID. Progress counts traversal checkpoints, including enumeration, at most once
per 100 ms across restarts. `cancel(id)` requests cancellation. `Event::Finished`
acknowledges cancellation, supersession, failure or completion. `completed()`
returns the last successful scan. Cache writes use a temporary file and rename.
An unsafe or unavailable cache or an index over 8 MiB leaves persistence disabled
for that scan. Keep the scanner alive across refreshes. Dropping it joins its worker.

For external verification on a provisioned Linux host, run from the repository
root with dependencies already available offline. Use a temporary fixture root.

```bash
cargo test --offline --locked -p cm-adapters
probe=$(cargo test --offline --locked --release -p cm-adapters --test ac --no-run --message-format=json |
  python3 -c 'import json,sys; print(next(m["executable"] for m in map(json.loads,sys.stdin) if m.get("executable") and m["target"]["name"]=="ac"))')
/usr/bin/time -v "$probe" --exact scan::synthetic_scale_probe --nocapture
```

The release test generates 500 cars with skins and 500 tracks with default
and named layouts, including one malformed skin. Record the first `scan_us`
(cold traversal), the first five `cache_ready_us` values (submission to cached
index), and `cancel_ack_us` (request to terminal receipt), all in microseconds.
The final warm load follows corruption and rebuild. Record maximum resident
set size in KiB for the entire test process, including fixture construction
and source comparisons. Record CPU, RAM, storage, OS and revision alongside
the results. These are backend timings in one process. G03 still needs five
release process starts through interactive GUI search on documented hardware
after JGT-9/10, with all samples, median under 3 s and maximum reported.

## Offline content thumbnails

Use `cm_adapters::ac::preview::Previews::new(content: &Path, index: Arc<ContentIndex>) -> Result<Previews, Problem>`
with the backend's absolute content directory and the completed scan for that
installation. Replace the service on rescan or installation change and discard
old replies. Pass only `Item::Car(CarId)`, `Item::Skin(SkinId)`, `Item::Track(TrackId)`
or `Item::Layout(LayoutId)` to `request(&Item) -> std::sync::mpsc::Receiver<Outcome>`.
Poll the receiver off the rendering path. Two shared workers handle up to eight
additional queued requests across installations. A full queue returns `Busy`
immediately. Retry visible items when capacity frees up.

| Indexed item            | Directory under content      | First choice  |
| ----------------------- | ---------------------------- | ------------- |
| Car                     | `cars/<car>/ui`              | `badge.png`   |
| Skin                    | `cars/<car>/skins/<skin>`    | `preview.png` |
| Track or default layout | `tracks/<track>/ui`          | `preview.png` |
| Named layout            | `tracks/<track>/ui/<layout>` | `preview.png` |

After an absent badge, use the same sequence as the other items. Try
`preview.png`, `preview.jpg`, then `preview.jpeg`. Only absence permits fallback.
Use placeholders for `Missing` (no candidate) and `Invalid` (unknown or unsafe
identity, replaced root, unsafe file, read failure or rejected image). Each
request checks parent membership, revalidates the content, cars and tracks
directories and opens only local, singly linked regular files without symlinks.

Use static non-interlaced PNG or 8-bit baseline three-component JPEG with one
interleaved scan, 4:4:4, 4:2:2 or 4:2:0 sampling and at most 256 segments through
the scan header. Match the extension. Limits are 16 MiB encoded, 8192 pixels
per side, 16 million pixels and 64 MiB decoded pixel data including high bit
depths. PNG uses row decoding with a 4 MiB decoder allocation limit.
`Outcome::Thumbnail(Arc<[u8]>)` contains an RGBA8 PNG up to 2 MiB, scaled
without enlargement to fit 512 × 512. Each service keeps up to 16 results in
memory. Reads recheck the source and hash the format and bytes before reuse,
so even same-size edits invalidate a hit. No cache destination is required.

For external verification, refresh Cargo.lock for the new dependencies and
run `cargo fmt --all` before checking the final diff. On a provisioned Linux
host with the locked dependencies available, run the synthetic probes.

```bash
cargo fmt --all -- --check
cargo test --offline --locked -p cm-adapters --lib ac::preview::
cargo test --offline --locked -p cm-adapters --test ac preview::
cargo clippy --offline --locked -p cm-adapters --all-targets -- -D warnings
```

Check the two active and eight queued jobs, rejection and recovery, header
limits, output dimensions, priority changes, eviction and installation
isolation. The mixed fixtures exercise truncation, oversized files, unsafe
links, a socket and root replacement alongside valid images. For process
memory measurements, use the release test executable from the indexing
probe with `/usr/bin/time -v "$probe" preview:: --test-threads=1`. Peak RSS
includes fixtures, workers, encoded inputs and cache in addition to pixels.
