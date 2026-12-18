import { ArchiveDrops } from "./ArchiveDrops";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { SetupPanel } from "./SetupPanel";
import { Settings, Online, ModsPanel, invite } from "./Garage";
import { Drive } from "./Drive";
import type { Choice } from "./ipc";
import { Pair } from "./Picker";
import { useKeyboardFocus } from "./useKeyboardFocus";
import {
  changeScan,
  updateSetup,
  type SetupAction,
  getLibrary,
  type Snapshot,
  getStatus,
  isLibraryChanged,
  type Status,
  type StatusFailure,
} from "./ipc";

const messages: Record<StatusFailure["code"], string> = {
  invalidRequest: "The desktop app rejected the request. Check that both versions match.",
  locationsUnavailable: "Set an absolute home or XDG directory and restart the app.",
  unavailable: "The desktop service did not return a valid status. Retry or reopen the app.",
};

const integration = { notConfigured: "Not configured", selected: "Selected" };

function Details({ status }: { status: Status }) {
  return (
    <>
      <dl>
        <div>
          <dt>Desktop app</dt>
          <dd>v{status.appVersion}</dd>
        </div>
        <div>
          <dt>Application paths</dt>
          <dd className="ready">Resolved</dd>
        </div>
        <div>
          <dt>Steam integration</dt>
          <dd>{integration[status.steam]}</dd>
        </div>
        <div>
          <dt>Game integration</dt>
          <dd>{integration[status.game]}</dd>
        </div>
      </dl>
      <p>No installation selected. Game files remain untouched.</p>
    </>
  );
}

function StatusPanel() {
  const { isFetching, error, data, refetch } = useQuery<Status, StatusFailure>({
    queryKey: ["status"],
    queryFn: getStatus,
    retry: false,
    networkMode: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });

  let label = "Refresh";
  if (error) label = "Retry";
  if (isFetching) label = "Checking…";

  return (
    <section aria-labelledby="status">
      <div className="toolbar">
        <h2 id="status">Local status</h2>
        <button aria-disabled={isFetching} onClick={() => !isFetching && void refetch()}>
          <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M20 10a8 8 0 1 0-1 7M20 4v6h-6"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
            />
          </svg>
          {label}
        </button>
      </div>
      <div role="status" aria-atomic="true">
        {isFetching && <p>Checking local application paths…</p>}
        {!isFetching && !error && data && <Details status={data} />}
      </div>
      {!isFetching && error && (
        <div role="alert">
          <strong>Local status unavailable</strong>
          <p>{messages[error.code]}</p>
        </div>
      )}
    </section>
  );
}

function scanning(data?: Snapshot) {
  return data?.phase === "scanning" || data?.phase === "cached";
}

function countLabel(count: number, label: string) {
  return `${count} ${label}${count === 1 ? "" : "s"}`;
}

function Launcher() {
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <div>
      <button
        className="secondary"
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          try {
            setNote(await invoke<string>("practice", { action: { action: "startLauncher" } }));
          } catch (e) {
            setNote(typeof e === "string" ? e : "Could not start Assetto Corsa.");
          } finally {
            setBusy(false);
          }
        }}
      >
        Start AC launcher
      </button>
      {note && <p role="status">{note}</p>}
    </div>
  );
}
function Library() {
  const [tab, setPage] = useState("Online");
  const [initial, setInitial] = useState("");
  useEffect(() => {
    if ("__TAURI_INTERNALS__" in window)
      void invite()
        .then((link) => {
          if (link) {
            setInitial(link);
            setPage("Online");
          }
        })
        .catch(() => {});
  }, []);
  const [[car, skin], setCar] = useState<[Choice | undefined, Choice | undefined]>([
    undefined,
    undefined,
  ]);
  const [[track, layout], setTrack] = useState<[Choice | undefined, Choice | undefined]>([
    undefined,
    undefined,
  ]);
  const client = useQueryClient();
  const restoring = useRef(false);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const { data, error, refetch, isFetching } = useQuery({
    queryKey: ["library"],
    queryFn: () => getLibrary(client.getQueryData<Snapshot>(["library"])),
    retry: (count, reason) => String(reason) === "stale" && count < 2,
    retryDelay: 50,
    networkMode: "always",
    refetchInterval: (query) => (!pending && scanning(query.state.data) ? 750 : false),
    refetchOnWindowFocus: (query) => !pending && !!query.state.data?.setup,
  });
  const busy = scanning(data);

  useEffect(() => {
    if (!busy || pending) return;
    let live = true;
    const stop = listen("library-changed", ({ payload }) => {
      if (live && isLibraryChanged(payload)) void refetch({ cancelRefetch: false });
    }).catch(() => undefined);
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten?.());
    };
  }, [busy, pending, refetch]);

  useLayoutEffect(() => {
    if (!restoring.current || pending) return;
    restoring.current = false;
    if (document.activeElement === document.body) {
      document.getElementById("installation")?.focus({ preventScroll: true });
    }
  }, [pending, data]);

  async function act(action?: SetupAction) {
    if (!data || pending) return;
    setPending(true);
    setFailed(false);
    try {
      if (action && data.setup) {
        restoring.current = true;
        await client.cancelQueries({ queryKey: ["library"] });
        await updateSetup(data.setup.revision, action);
      } else {
        await changeScan(data.scan, busy);
      }
    } catch (reason) {
      setFailed(reason !== "stale");
    } finally {
      await refetch();
      setPending(false);
    }
  }

  if (error) {
    return (
      <section>
        <p role="alert">
          Library unavailable. Check the desktop service and absolute HOME or XDG paths, then retry.
        </p>
        <button aria-disabled={isFetching} onClick={() => !isFetching && void refetch()}>
          Retry library
        </button>
      </section>
    );
  }
  if (!data) return <p role="status">Checking library…</p>;
  const page = data.setup?.selected ? tab : "Drive";
  const panel = (
    <>
      {data.setup && <SetupPanel setup={data.setup} pending={pending} act={act} />}
      {failed && <p role="alert">Could not complete the request. Try again.</p>}
    </>
  );
  if (data.phase === "unconfigured") {
    return (
      <>
        <div className="hero">
          <span>Steam App ID 244210</span>
          <h1>Assetto Corsa</h1>
          <p>Library unavailable until a game installation is configured.</p>
        </div>
        {panel}
        <StatusPanel />
      </>
    );
  }

  const { phase, index, generation } = data;
  let action = "Refresh library";
  if (busy) action = "Cancel scan";
  if (phase === "failed" || phase === "cancelled") action = "Retry scan";

  return (
    <div className="library">
      <div className="toolbar intro">
        <div>
          <span className="eyebrow">Assetto Corsa / Local library</span>
          <h1>{page === "Drive" ? "Content selection" : page}</h1>
          {page === "Drive" && <p>Search by name or ID. Use ↑ ↓ to browse and Enter to select.</p>}
        </div>
        <button aria-disabled={pending} onClick={() => void act()}>
          {action}
        </button>
      </div>
      <div className="scan" role="status">
        {busy && <progress aria-label="Scanning content" />}
        {phase === "cached" && "Cached results · Checking for changes… "}
        {phase === "scanning" && "Scanning library… "}
        {busy && data.steps + " steps"}
        {phase === "ready" &&
          index &&
          `${countLabel(index.cars.length, "car")} · ${countLabel(index.tracks.length, "track")}`}
        {phase === "ready" && !data.persisted && " · Cache unavailable"}
        {phase === "cancelled" && "Scan cancelled."}
        {phase === "failed" && "Scan failed. Check access to the installation and retry."}
        {!busy && phase !== "ready" && index && " Showing the last completed scan."}
      </div>
      {data.setup?.selected && (
        <nav aria-label="Workspace" className="segmented pages">
          {["Online", "Drive", "Mods", "Settings"].map((tab) => (
            <button key={tab} aria-pressed={tab === page} onClick={() => setPage(tab)}>
              {tab}
            </button>
          ))}
        </nav>
      )}
      {data.setup?.readiness.confirmed && page === "Drive" && <Launcher />}
      {page === "Settings" && panel}
      {page !== "Settings" && failed && <p role="alert">Could not refresh the library.</p>}
      {page === "Online" && index && (
        <Online
          key={`online-${generation}`}
          initial={initial}
          remember={setInitial}
          library={index}
          generation={generation}
          confirmed={!!data.setup?.readiness.confirmed && phase === "ready"}
          mods={() => setPage("Mods")}
        />
      )}
      {page === "Settings" && data.setup?.readiness.confirmed && (
        <Settings key={`settings-${data.setup.epoch}`} />
      )}
      {page === "Mods" && data.setup?.readiness.confirmed && (
        <ModsPanel key={`mods-${data.setup.epoch}`} />
      )}
      {page !== "Settings" && data.setup?.selected && !data.setup.readiness.confirmed && (
        <button onClick={() => setPage("Settings")}>Finish installation setup in Settings</button>
      )}
      <div hidden={page !== "Drive"}>
        {index && (
          <>
            {index.warnings.length > 0 && (
              <details className="warning">
                <summary>{countLabel(index.warnings.length, "library warning")}</summary>
                <p>{index.warnings.map((w) => w.source + " · " + w.problem).join(", ")}</p>
              </details>
            )}
            {!index.cars.length && !index.tracks.length && (
              <p>Library empty. Refresh after adding local content.</p>
            )}
            <div className="grid" key={data.setup?.epoch}>
              <Pair
                number="01"
                onChoice={setCar}
                label="Cars"
                dependent="Skins"
                items={index.cars}
                generation={generation}
              />
              <Pair
                number="02"
                onChoice={setTrack}
                label="Tracks"
                dependent="Layouts"
                items={index.tracks}
                generation={generation}
              />
            </div>
          </>
        )}
      </div>
      {data.setup?.selected && (
        <Drive
          compact={page !== "Drive"}
          key={`drive-${data.setup.epoch}`}
          generation={generation}
          ready={phase === "ready" && !!index && !pending}
          confirmed={data.setup.readiness.confirmed}
          car={car}
          skin={skin}
          track={track}
          layout={layout}
        />
      )}
    </div>
  );
}

export default function App() {
  const main = useKeyboardFocus();
  const [fullscreen, setFullscreen] = useState(false);
  const [windowError, setWindowError] = useState(false);
  function toggle() {
    void invoke<boolean>("practice", { action: { action: "toggleFullscreen" } })
      .then((value) => {
        setFullscreen(value);
        setWindowError(false);
      })
      .catch(() => setWindowError(true));
  }
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "F11") {
        e.preventDefault();
        if (!e.repeat) toggle();
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  return (
    <>
      <header>
        <div className="wrap">
          <span className="brand">Content Manager Linux</span>
          <span className="mode">Assetto Corsa</span>
          <button className="secondary" aria-keyshortcuts="F11" tabIndex={-1} onClick={toggle}>
            {fullscreen ? "Exit fullscreen" : "Fullscreen"} · F11
          </button>
          {windowError && <span role="alert">Could not switch fullscreen.</span>}
        </div>
      </header>
      <main ref={main} className="wrap">
        <Library />
        {"__TAURI_INTERNALS__" in window && <ArchiveDrops />}
      </main>
    </>
  );
}
