set -euo pipefail

sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export HOME="$sandbox/home"
export TMPDIR="$sandbox/tmp"
export XDG_CONFIG_HOME="$sandbox/config"
export XDG_DATA_HOME="$sandbox/data"
export XDG_CACHE_HOME="$sandbox/cache"
export XDG_STATE_HOME="$sandbox/state"
export XDG_RUNTIME_DIR="$sandbox/runtime"
mkdir -m 700 "$HOME" "$TMPDIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" \
  "$XDG_CACHE_HOME" "$XDG_STATE_HOME" "$XDG_RUNTIME_DIR"

if [[ -e fixtures || -L fixtures ]]; then
  echo "Unverified fixtures directory. Only in-memory synthetic samples are approved." >&2
  exit 1
fi

sha256sum Cargo.lock package-lock.json > "$sandbox/locks"
npm ci --ignore-scripts
cargo metadata --locked --format-version 1 > /dev/null
npm run format:check
npm run lint
npm test

cargo run --locked -p cm-adapters --example practice -- --simulate match | tee "$sandbox/practice"
if ! grep -q '^simulation=true actual_evidence=none G01=pending tool=fake ' "$sandbox/practice" ||
  ! grep -qx 'scenario=Match' "$sandbox/practice" ||
  ! grep -qx 'experiment=Ok(true) restored=Ok(true)' "$sandbox/practice"; then
  echo "Expected a synthetic practice match and successful restoration." >&2
  exit 1
fi

npm run build
cargo build --locked --workspace --features content-manager-linux/custom-protocol
sha256sum --check "$sandbox/locks"
