# Content Manager Linux

An independent Arch Linux desktop shell for owners of Assetto Corsa (Steam app 244210).
Created by Joao Gomes with JG Factory.

The status panel reports the native build version and whether local application paths can
be resolved. Resolution only constructs paths. It says nothing about write access or
directory existence. Steam and Assetto Corsa integrations are unconfigured. The app
does no discovery, installation checks, game file edits or launching.

## Local development

Use stable Rust, Node 22.12+ with npm, and the Arch Linux Tauri 2 development prerequisites
including a native toolchain, pkgconf, GTK 3 and WebKitGTK 4.1. From the workspace root,
generate the two initial lockfiles once on a provisioned machine.

```sh
npm install --package-lock-only --ignore-scripts
cargo generate-lockfile
```

Keep `package-lock.json` and `Cargo.lock` at the root for review. With those in place run

```sh
npm ci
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
both integrations say “Not configured”, and application paths resolve. Check the
session network monitor for attempted outbound connections. Inspect the window at
1280×720, 1920×1080, 3440×1440 and 360×480 with reduced motion enabled. Confirm
readable text, vertical scrolling where needed and visible Tab focus. Activate Refresh
with Space and Enter and verify focus stays on the button. Check the alert and Retry
in browser-only mode and the keyboard recovery case in Vitest.

## Boundaries

- `cm-domain` owns the status and location contracts. `cm-adapters` separates Linux
  path resolution from the unconfigured Steam and game implementations. Absolute XDG
  roots take precedence over home defaults. Each gets a `content-manager-linux` suffix.
- Only the local main window receives `allow-get-status`. The host validates the whole
  JSON body `{"version":1}`. Replies use camelCase fields and errors use a stable
  `code`. Paths and native errors stay out of the UI. No event permissions are needed.
  Future events should use resource-specific names such as `status-changed`, versioned
  camelCase payloads, typed Rust and TypeScript definitions and scoped listeners with
  cleanup. Keep refresh requests separate from notifications.
- Use synthetic data only. Put shared samples in `fixtures/<adapter>/` and construct
  isolated roots in tests. Never include game assets, proprietary content, real Steam
  libraries, identifiers tied to people, personal paths, credentials or machine logs.
