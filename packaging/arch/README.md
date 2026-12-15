# Internal Arch desktop evaluation

G05 awaits external evidence. Use a disposable, network-disconnected x86_64 Arch Linux VM,
a clean checkout of the candidate and an ordinary user with a fresh, nonpersonal account.
Keep Steam, games, personal mounts, credentials, user build overrides and custom Cargo or npm
configuration absent. Use an executable writable filesystem with space for a native release
build. The checkout can be read-only. Keep outputs and disposable caches outside it, under
neutral paths without spaces. No installation, signing, publication or system changes are
part of this procedure. Public identity, redistribution rights and licensing remain open.

## Provisioned inputs

- Use one recorded Arch snapshot with stock makepkg settings (zstd packages, neutral packager,
  no custom hooks), base-devel including fakeroot, pacman, libarchive, zstd, git, pkgconf,
  Python 3.11+, desktop-file-utils, Node 24 with npm and stable Rust with Cargo. The system
  package database must satisfy the PKGBUILD, including the Rust provider. Provision the
  stable toolchain and rust-toolchain.toml components in advance if using rustup.
- Provide writable offline npm and Cargo cache copies for both committed locks, including
  dev dependencies, Linux native npm binaries, crate archives and registry indexes.
  A missing dependency or stale lock fails the run. Reprovision separately and restart
  cleanly. Never refresh locks during packaging.
- Provide the runtime packages below, a working font and graphics stack, procfs, util-linux
  with unprivileged user and network namespaces, Xvfb with xvfb-run and xauth, dbus-run-session,
  ImageMagick 7 with X11, Tesseract with English data and a working WebKit sandbox.
  Leave sandbox protections enabled.

## External verification

Run at the project root. The example assumes disposable cache copies under /work and a new
output directory. Record the candidate revision, guarded file manifest, snapshot, tool
versions and cache identifiers. Include any pending packaging files in the external guard.
The wrapper takes application sources from HEAD and the packaging files from the worktree.

```sh
export CARGO_HOME=/work/cargo
export npm_config_cache=/work/npm
export LC_ALL=C
out=/work/cm-build
git rev-parse HEAD
rustc -Vv
cargo -V
node -v
npm -v
makepkg --version
python -B packaging/arch/test_check.py
bash packaging/arch/build.sh "$out"
(cd "$out" && sha256sum --check --quiet inputs.sha256 && python check.py package)
bsdtar -tvf "$out/cm-internal-0.1.0-1-x86_64.pkg.tar.zst"
bsdtar -xOf "$out/cm-internal-0.1.0-1-x86_64.pkg.tar.zst" .PKGINFO .BUILDINFO
bash packaging/arch/smoke.sh "$out"
git status --short
```

Stop on any failure. Compare the external guard before and after. Repeat from a new directory
after each change. This reproduces the procedure. Toolchain versions, paths and makepkg
timestamps can affect bytes. Keep logs, hashes and screenshots internal.

The wrapper stages selected tracked paths in project, verifies their digests after makepkg
and keeps generated schemas, node_modules, dist and target there. Cargo needs the declared
practice example path for manifest discovery. Only the desktop bin is selected. The locked
offline npm install skips lifecycle scripts. TypeScript and Vite build the embedded frontend
before frozen release Cargo with custom-protocol, following scripts/ci.sh without invoking
the manifest-editing desktop CLI, synthetic-library, examples, a dev server or a bundler
for other platforms.

Expect cm-internal-0.1.0-1-x86_64.pkg.tar.zst under the output directory. Review .PKGINFO,
.BUILDINFO and .MTREE as internal build records, including paths, packager and host package
inventory. Reject private identifiers. Only three payload files and their parent directories
are allowed. Expect root ownership, a 0755 usr/bin/cm-internal, a 0644
usr/share/applications/cm-internal.desktop and a 0644
usr/share/icons/hicolor/128x128/apps/cm-internal.png. No links, install hooks, workspace
copies, .team data, fixtures, caches, tests, experiments, Steam, Proton or game assets.
The checker validates desktop syntax and exact fields, compares bytes with local inputs
and prints hashes, ELF headers, direct NEEDED entries and resolved libraries. Only run
these checks on the trusted local build. Record missing libraries and reconcile the library
paths with Arch package owners using pacman -Qo before accepting the inventory.

The smoke check rechecks the archive and starts its extracted executable from checked in a
fresh working directory with empty HOME and XDG roots, a private bus and virtual display,
and a new network namespace. Expect the process to stay alive and OCR to recognize
“No verified installations found”. Review startup.png for readable setup, manual validation,
no selected installation and no error dialog. Record stderr, missing runtime components
and the sandbox network monitor's observations. Reject outbound attempts or dev-server
requests. Isolation alone cannot establish absence of attempts. Investigate OCR or display
failures from the screenshot and logs before counting a pass. Close and discard the VM.

## Runtime and origin inventory

- PKGBUILD declares glibc, gcc-libs, gtk3, webkit2gtk-4.1, libsoup3 and hicolor-icon-theme.
  GTK 3 supplies the native diagnostics save dialog in src-tauri/src/diagnostics/save.rs.
  WebKitGTK renders local assets. GLib, GDK, Cairo, JavaScriptCore, image loaders, fonts,
  display and D-Bus services come from the host. Confirm actual transitive libraries and
  dynamically loaded components on the target. Cargo.lock alone cannot establish a host
  requirement for optional integrations such as libappindicator 0.10.0.
- Cargo.toml links local cm-domain and cm-adapters through src-tauri/Cargo.toml. Cargo.lock
  records crates.io sources and checksums including Tauri 2.13.1, Wry 0.58.2, gtk 0.19.0,
  webkit2gtk 3.1.0, soup3 0.9.0, futures-channel 0.3.34, serde 1.0.230, serde_json 1.0.157,
  libc 0.2.191, png 0.18.1, sha2 0.11.3, zune-core 0.5.4 and zune-jpeg 0.5.15.
  tauri-build 2.8.1 runs at build time.
- package-lock.json records npm registry URLs and integrity values. Embedded code includes
  React and React DOM 19.3.1, TanStack React Query 5.108.7 and Tauri API 2.13.0.
  TypeScript 5.8.3, Vite 7.3.8 and its React plugin 5.2.0 are build inputs.
  Node, npm, Rust and Cargo are unnecessary for launching the extracted binary.
- Repository assets trace to 709101c. src-tauri/icons/icon.png is the configured 128×128
  RGBA icon, reused unchanged. src/styles.css references src/circuit.svg. check.py pins
  both SHA-256 values and limits dist to the HTML, JS, CSS and matching SVG. Earlier
  authorship, third-party rights and distribution permissions remain unverified.
- The provisional launcher leaves the existing Tauri title and identifier unchanged.
  The local main window retains only the nine commands in src-tauri/build.rs and event
  listen/unlisten from src-tauri/capabilities/main.json. check.py pins that set and the
  production CSP. There are no extra desktop actions, URL handlers or privileged helpers.
