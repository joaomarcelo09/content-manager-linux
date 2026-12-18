import { invoke } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { useState, useRef } from "react";
import type { Choice } from "./ipc";

type Session = {
  online?: boolean;
  cspFailed?: boolean;
  phase: string;
  key?: string;
  active?: boolean;
  target?: string;
  directory?: string;
  label?: string;
  conflict?: string;
  recovery?: string;
};
type Preview = { target: string; token: string };
type Props = {
  compact?: boolean;
  generation: number;
  ready: boolean;
  confirmed: boolean;
  car?: Choice;
  skin?: Choice;
  track?: Choice;
  layout?: Choice;
};
const phases: Record<string, string> = {
  prepared: "Backup created. Preparing the session.",
  dispatched: "Launch requested. Waiting up to 120 seconds for the simulator.",
  running: "Simulator detected. Check the car, track and Practice session in game.",
  timeout: "Startup timed out. Waiting for the launch process to finish. Do not retry.",
  late: "Simulator started late. Exit normally before recovery.",
  failed: "Launch failed. Review the backup before trying again.",
  uncertain: "Session could not be verified. Confirm the game has closed before restoring.",
  interrupted: "Practice was interrupted. Check that the game has closed before recovery.",
  exited: "Simulator exited. Did the requested Practice load without manual changes?",
  kept: "You confirmed the session. Settings kept.",
  restored: "Recovery complete. The original settings are in place.",
};
function call<T>(action: Record<string, unknown>) {
  return invoke<T>("practice", { action });
}
function message(e: unknown) {
  return typeof e === "string"
    ? e
    : "Practice unavailable. Check the desktop connection and retry.";
}

export function Drive(props: Props) {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [cancelled, setCancelled] = useState("");
  const [review, setReview] = useState("");
  const guard = useRef(false);
  const query = useQuery({
    queryKey: ["practice"],
    queryFn: () => call<Session>({ action: "status" }),
    retry: false,
    networkMode: "always",
    refetchInterval: (q) => (q.state.data?.active ? 1000 : false),
  });
  const session = query.data;
  const pending = !!session && !["idle", "restored", "kept"].includes(session.phase);
  async function perform(work: () => Promise<unknown>) {
    if (guard.current) return;
    guard.current = true;
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(message(e));
    } finally {
      await query.refetch();
      guard.current = false;
      setBusy(false);
    }
  }
  const key = session?.key;
  if (props.compact && !pending) return null;
  return (
    <section className="drive" aria-labelledby="drive-title">
      <div className="toolbar">
        <h2 id="drive-title">
          {session?.online && pending ? "Online · Session status" : "Drive · Practice"}
        </h2>
        <button
          type="button"
          disabled={busy || query.isFetching}
          onClick={() => void query.refetch()}
        >
          Check status
        </button>
      </div>
      <details>
        <summary>Set up Steam for Practice</summary>
        <p>
          In Steam, open Assetto Corsa → Properties → General. If Launch Options is empty, enter the
          following line once. Keep any existing custom options intact.
        </p>
        <code>PROTON_LOG=1 STEAM_COMPAT_LAUNCHER_SERVICE=proton %command%</code>
        <p>
          This enables Proton logging and a service that lets local applications run commands inside
          the game environment. Remove the line to disable it. Use native Steam, CachyOS v3 and
          Runtime 4.
        </p>
        <p>
          Use Start AC launcher above and minimize it once idle. Start with a saved vanilla Practice
          using one car and a default layout. Never choose a race in the launcher while Drive is
          active.
        </p>
      </details>
      {!props.confirmed && (
        <p>Confirm the configuration destination in Current installation first.</p>
      )}
      {query.error && <p role="alert">{message(query.error)}</p>}
      {session && session.phase !== "idle" && (
        <div className="recovery">
          <p role="status">
            {session.phase === "failed" && session.cspFailed
              ? "CSP failed to initialize under Wine during this launch. Restore previous settings before trying offline Practice without CSP."
              : session.online && session.phase === "exited"
                ? "Simulator exited. Restore your previous configuration."
                : phases[session.phase]}
          </p>
          <strong>{session.label}</strong>
          {session.phase !== "restored" && (
            <>
              <p>
                Configuration · <bdi>{session.target}</bdi>
              </p>
              <p>
                Private backups · <bdi>{session.directory}</bdi>
              </p>
              {session.conflict ? (
                session.recovery && props.confirmed ? (
                  <div>
                    <p role="alert">
                      The online session changed race.ini. It may still contain the server password.
                    </p>
                    {review === session.recovery ? (
                      <>
                        <p>
                          Replace the changed file with the verified pre-session backup? This
                          discards edits made during the session.
                        </p>
                        <button
                          disabled={busy}
                          onClick={() =>
                            void perform(() => call({ action: "recoverOnline", token: review }))
                          }
                        >
                          Replace race.ini
                        </button>
                        <button disabled={busy} onClick={() => setReview("")}>
                          Cancel
                        </button>
                      </>
                    ) : (
                      <button disabled={busy} onClick={() => setReview(session.recovery!)}>
                        Review online recovery
                      </button>
                    )}
                  </div>
                ) : (
                  <p role="alert">
                    {session.conflict}{" "}
                    {session.online && "Close the official launcher and check status again."}
                  </p>
                )
              ) : session.active ? (
                <p>Wait for the simulator to exit normally.</p>
              ) : cancelled === key ? (
                <button onClick={() => setCancelled("")}>Review recovery</button>
              ) : (
                <div className="driveActions">
                  {session.phase === "exited" && !session.online && (
                    <button
                      disabled={!props.confirmed || busy}
                      onClick={() => void perform(() => call({ action: "keep", key }))}
                    >
                      Confirm in-game match and keep settings
                    </button>
                  )}
                  <button
                    disabled={!props.confirmed || busy}
                    onClick={() => void perform(() => call({ action: "restore", key }))}
                  >
                    Restore previous settings
                  </button>
                  <button disabled={busy} onClick={() => setCancelled(key ?? "")}>
                    Cancel recovery
                  </button>
                </div>
              )}
            </>
          )}
        </div>
      )}
      {error && <p role="alert">{error}</p>}
      {session && !pending && !query.error && (
        <Form
          key={JSON.stringify([
            props.generation,
            props.car?.id,
            props.skin?.id,
            props.track?.id,
            props.layout?.id,
            props.confirmed,
            props.ready,
            key,
            session.phase,
          ])}
          {...props}
          busy={busy || !!session.active}
          perform={perform}
        />
      )}
    </section>
  );
}
function Form({
  car,
  skin,
  track,
  layout,
  ready,
  confirmed,
  busy,
  generation,
  perform,
}: Props & { busy: boolean; perform: (work: () => Promise<unknown>) => Promise<void> }) {
  const [withoutCsp, setWithoutCsp] = useState(false);
  const [minutes, setMinutes] = useState(20);
  const [weather, setWeather] = useState("3_clear");
  const [preview, setPreview] = useState<Preview>();
  const [consent, setConsent] = useState(false);
  const selection = {
    car: car?.id,
    skin: skin?.id,
    track: track?.id,
    layout: layout?.id,
    minutes,
    weather,
  };
  const valid =
    ready &&
    confirmed &&
    car &&
    skin &&
    track &&
    layout?.id === "Default" &&
    track.children?.length === 1;
  function invalidate() {
    setPreview(undefined);
    setConsent(false);
  }
  return (
    <>
      <div className="driveFields">
        <div>
          <small>Car / Skin</small>
          <strong>
            {car?.name ?? "Select car"} · {skin?.name ?? "Select skin"}
          </strong>
        </div>
        <div>
          <small>Track / Layout</small>
          <strong>
            {track?.name ?? "Select track"} · {layout?.name ?? "Select layout"}
          </strong>
        </div>
        <label>
          Duration
          <select
            disabled={busy}
            value={minutes}
            onChange={(e) => {
              invalidate();
              setMinutes(Number(e.target.value));
            }}
          >
            <option value={10}>10 minutes</option>
            <option value={20}>20 minutes</option>
          </select>
        </label>
        <label>
          Practice mode
          <select
            disabled={busy}
            value={withoutCsp ? "vanilla" : "normal"}
            onChange={(e) => {
              invalidate();
              setWithoutCsp(e.target.value === "vanilla");
            }}
          >
            <option value="normal">Use installed settings</option>
            <option value="vanilla">Practice without CSP</option>
          </select>
        </label>
        <label>
          Weather
          <select
            disabled={busy}
            value={weather}
            onChange={(e) => {
              invalidate();
              setWeather(e.target.value);
            }}
          >
            <option value="3_clear">Clear</option>
            <option value="4_mid_clear">Mid Clear</option>
          </select>
        </label>
      </div>
      {!valid && (
        <p>
          Complete the library scan and choose a car, skin and track with a single default layout.
          Select the layout too.
        </p>
      )}
      {!preview ? (
        <button
          disabled={!valid || busy}
          onClick={() =>
            void perform(async () =>
              setPreview(
                await call<Preview>({ action: "preview", generation, selection, withoutCsp }),
              ),
            )
          }
        >
          Review Practice
        </button>
      ) : (
        <>
          <p>
            Ready · Drive will back up <bdi>{preview.target}</bdi> and apply these values.
          </p>
          {withoutCsp && (
            <p>CSP will be skipped for this Practice only. Online launches are unchanged.</p>
          )}
          <code>
            RACE.MODEL = {car?.id}
            {"\n"}CAR_0.SKIN = {skin?.id}
            {"\n"}RACE.TRACK = {track?.id}
            {"\n"}SESSION_0.DURATION_MINUTES = {minutes}
            {"\n"}WEATHER.NAME = {weather}
          </code>
          <label className="consent">
            <input
              type="checkbox"
              checked={consent}
              onChange={(e) => setConsent(e.target.checked)}
            />{" "}
            The Steam launcher is idle. I approve these changes to race.ini.
          </label>
          <div className="driveActions">
            <button
              disabled={!valid || !consent || busy}
              onClick={() =>
                void perform(async () => {
                  invalidate();
                  await call({
                    action: "start",
                    generation,
                    selection,
                    withoutCsp,
                    token: preview.token,
                  });
                })
              }
            >
              Start Practice
            </button>
            <button disabled={busy} onClick={invalidate}>
              Cancel
            </button>
          </div>
        </>
      )}
    </>
  );
}
