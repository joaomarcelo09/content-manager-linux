#!/usr/bin/env bash
set -euo pipefail

root=$(git rev-parse --show-toplevel)
cd "$root"
work=$(realpath -m "${1:?provide a new external build directory}")
[[ $EUID != 0 && $work != "$root" && $work != "$root/"* ]]
[[ $CARGO_HOME = /* && $npm_config_cache = /* ]]
inputs=(Cargo.toml Cargo.lock rust-toolchain.toml package.json package-lock.json
  tsconfig.json vite.config.ts index.html src/{App,DiagnosticsPanel,Picker,SetupPanel,Thumbnail,main}.tsx
  src/{circuit.svg,ipc.ts,styles.css,useKeyboardFocus.ts} crates/{domain,adapters}/{Cargo.toml,src}
  crates/adapters/examples/practice/main.rs
  src-tauri/{Cargo.toml,build.rs,tauri.conf.json,capabilities,icons/icon.png,src})
git diff --exit-code --quiet HEAD -- "${inputs[@]}"
mkdir -m700 "$work"
mkdir "$work/project"
git archive HEAD -- "${inputs[@]}" | bsdtar -xf - -C "$work/project"
cp packaging/arch/{PKGBUILD,cm-internal.desktop,check.py} "$work/"
cd "$work"
find project -type f -print0 | sort -z | xargs -0 sha256sum > inputs.sha256
python check.py policy
export PKGDEST="$work" BUILDDIR="$work"
export PACKAGER='Internal evaluation'
makepkg --cleanbuild --nosign --noconfirm
sha256sum --check --quiet inputs.sha256
python check.py package
sha256sum cm-internal-*.pkg.tar.zst
