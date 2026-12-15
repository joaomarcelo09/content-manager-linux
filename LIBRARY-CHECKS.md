# Offline library verification

Use a disposable checkout with the desktop build prerequisites and npm dependencies already installed. Run `python3 scripts/library_fixture.py large` from the repository root. The generator creates a fresh ignored `target/jgt9` and refuses to overwrite an existing fixture. Use a fresh checkout or move that directory aside between variants. Keep the same directory throughout warm measurements.

Run `npm run desktop -- --features synthetic-library` for interactive development. The opt-in Rust feature uses only the fixed build workspace fixture and a separate cache at `target/jgt9/cache/content-manager-linux`. It exercises the actual scanner, IPC, preview workers and UI. Do not distribute this build. Use the default build below for onboarding.

## Default desktop onboarding

Build the default executable with `npm run build:desktop` in the disposable checkout. Generate the large synthetic fixture as above. Use a disposable offline graphical session, with its display and runtime directory available. In a fresh Bash subshell from the repository root, run the following commands. Keep this subshell and sandbox for all subsequent steps. Exit the app between invocations.

```bash
sandbox=$(mktemp -d) || exit 1
export HOME="$sandbox/home"
export XDG_CONFIG_HOME="$sandbox/config" XDG_CACHE_HOME="$sandbox/cache"
export XDG_DATA_HOME="$sandbox/data" XDG_STATE_HOME="$sandbox/state"
mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME"
a="$HOME/.local/share/Steam"
b="$XDG_DATA_HOME/Steam"
game=steamapps/common/Racing
users=steamapps/compatdata/244210/pfx/drive_c/users
settings="$XDG_CONFIG_HOME/content-manager-linux/installation.json"
desktop="$PWD/target/release/content-manager-linux"
make_library() {
  mkdir -p "$1/$game"
  cp -R target/jgt9/content "$1/$game/"
  printf synthetic > "$1/$game/acs.exe"
  printf '"AppState" { "appid" "244210" "installdir" "Racing" }' > "$1/steamapps/appmanifest_244210.acf"
  printf '"libraryfolders" {}' > "$1/steamapps/libraryfolders.vdf"
}
"$desktop"
```

1. Expect zero installations. Use Tab and Enter to submit a missing absolute path. Check the validation notice and absence of settings. Exit. Run `make_library "$a"` then `"$desktop"`. Verify automatic selection, missing prefix guidance, unknown compatibility and usable keyboard browsing. Validate `$a/$game` via Switch installation using its expanded path. Exit and restart. Check the same selection and the isolated cache.
2. Exit, run the following block and expect two choices with no automatic selection. Select Racing under the home Steam root. Check that the version appears as a hint. Review the exact external folder, allow inspection and verify the resolved directory before confirming. Confirm with Space. Verify that browsing stays read-only.

```bash
make_library "$b"
mv "$settings" "$sandbox/first-selection"
mkdir -p "$a/$users/tester" "$sandbox/docs/Assetto Corsa" "$sandbox/other/Assetto Corsa"
printf 'fixture-1' > "$a/steamapps/compatdata/244210/version"
ln -s "$sandbox/docs" "$a/$users/tester/Documents"
"$desktop" &
```

3. In the same shell, move `"$sandbox/docs/Assetto Corsa"` to `"$sandbox/old"` and recreate the original directory. Refresh library and expect a new confirmation. Repeat the replacement before clicking Confirm destination and check that the stale review fails. Run `ln -sfn "$sandbox/other" "$a/$users/tester/Documents"` and Discover again. Require fresh inspection and confirmation. Create `"$a/$users/second/Documents"` with `mkdir -p` and check the ambiguity guidance. No configuration files should appear.
4. Use the keyboard and visual checks below, tabbing through setup before Cars. Select a car, skin, track and layout. Switch to the data Steam root with identical IDs during a scan. Verify cleared choices, searches, previews and readiness. Create `"$b/$game/content/cars/added"` with `mkdir`, refresh and find added. Cancel and retry. Exit. Repeat the warm measurements below with the default executable, unchanged B and cache at `$XDG_CACHE_HOME/content-manager-linux`.
5. Exit and move `"$b/$game"` to `"$sandbox/removed"`. Restart and verify the old library is unavailable until explicit selection. Exit and write `printf '{' > "$settings"`. Restart, verify the recovery notice and select A. Restart and verify consent was not restored. Discard the disposable sandbox after exit.

## Keyboard and visual checks

- In native WebKitGTK with default compositing, check both 360×480 and 1280×720 at normal and enlarged text. Include the reported 2× desktop scale (GDK_DPI_SCALE=2, devicePixelRatio 2). Record WebKitGTK version, scale and actual window size. Wait for Refresh library, press Tab twice from initial focus and capture the rendered window. Inspect the screenshot for the full Search cars field and focus outline. DOM bounds, accessibility and hit tests alone cannot confirm visible rendering.
- At both sizes, press Down then Enter on the first car. Capture the focused result again after the summary and thumbnails settle. Verify the selected button and outline are fully visible. Use Tab and Shift+Tab through both pairs, check the page controls and use arrows and Enter across page boundaries. Repeat with Space and check focus recovery after removal. Check that clipped viewport targets center immediately, sufficient inner scrolling leaves the viewport still and visible controls stay in place. Rapidly change focus and click a partially visible input to check for delayed jumps. Cover refresh, cancellation and retry.
- Set the root font size to 200% at 360×480. Inspect loading, missing and invalid preview labels in rows and selected summaries. Check that each word stays intact inside its box, with no overlap or clipping. Verify long names and IDs wrap, valid images remain contained and the page has no horizontal overflow at any tested size.
- At 1920×1080 with the same enlarged text, use Down from Search cars to focus the first result. Press Enter without moving focus. After the selection header and previews settle, confirm the entire pressed button and its outline remain visible. Repeat with Space and check that selecting by pointer does not trigger corrective scrolling.
- The large variant has 1,000 cars, 1,500 skins, 300 tracks and 650 layouts including defaults. Check 1280×720, 1920×1080 and 3440×1440 at normal and enlarged text (including 200%). Record viewport, scale, theme and captures. Check scrolling, focus rings, wrapping and selected identities at each size.
- Tab from the scan action into Cars. Search for Éclair. Use Down to enter results, arrows to move, Home and End to jump and Enter to select. Check gt_0000 and gt_0001 are distinct. Tab through the page controls to Skins. Search for 海 and distinguish night and ocean. Select Åsen and search for 短い under ring_0000. Check club and short separately. Switch parents and verify the dependent choices clear even with matching names or IDs.
- Search gt_0002, gt_0003 and gt_0004 for missing preview, invalid preview and malformed metadata. Search for a nonexistent name and clear it. Verify five results per page, last-page access and keyboard focus across page boundaries.
- With gt_0000 and ring_0000 selected, move only the synthetic directories `target/jgt9/content/cars/gt_0000/skins/night` and `target/jgt9/content/tracks/ring_0000/ui/club` outside content after selecting those children. Refresh and check unavailable messages. Repeat with the parent directories. Check that removed selections stay cleared after another refresh and that late thumbnails never switch to a different item.
- During a scan activate Cancel, check the last completed results or the cleared provisional state, then retry. On fast machines use the controlled frontend tests for transient states. Restart after a successful scan to exercise provisional results. The `empty` variant provides empty cars and tracks directories. The `failed` variant omits content so retry remains accessible.

## G03 release measurements

Run `npm run build:desktop -- --features synthetic-library` and launch the release executable directly from `target/release/content-manager-linux`. Prime the unchanged large fixture once, wait for scan completion without “Cache unavailable”, confirm an `index-*` file in the synthetic cache and exit. Preserve the content root, cars and tracks directories and the cache between process starts. Refresh runs a rescan and does not exercise startup cache loading. The `synthetic_startup_emits_cached_index_before_revalidation` regression checks the cached event and subsequent authoritative completion even when the provisional UI is too brief to observe. Use an external desktop automation harness with a monotonic clock. Start the clock immediately before spawning the process. Locate the enabled Search cars field via accessibility, focus it, enter Veloce 0999 and stop when the matching gt_0999 result is available for keyboard selection. Record whether provisional data was visible. Exit completely between five warm starts. Do not include builds or fixture creation in samples.

Record reviewed revision, CPU, RAM, storage, OS/kernel, display server, WebKitGTK version, viewport, scale, load, automation polling interval, fixture counts and cache conditions. Report all five process-to-interactive times in milliseconds, median (third sorted value, target below 3,000 ms) and maximum. Record any failed starts separately. Scanner elapsed or traversal times describe backend work only and cannot establish G03. No measurements are included here.

External checks include `npm run format:check`, `npm run lint`, `npm test`, `npm run build` and the desktop build. Exercise the feature separately with `cargo test --locked -p content-manager-linux --features synthetic-library`. Keep hosted desktop, GitGuardian and reviewed-head checks as merge gates.
