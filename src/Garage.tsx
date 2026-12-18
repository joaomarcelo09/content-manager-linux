import { Csp, modules, type Controls } from "./Csp";
import { Video } from "./Video";
import { DriverProfile, readDriver } from "./DriverProfile";
import { invoke } from "@tauri-apps/api/core";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, useRef, useEffect } from "react";
import type { Library } from "./ipc";

function call<T>(action: Record<string, unknown>) {
  return invoke<T>("practice", { action });
}
export function invite() {
  return call<string | null>({ action: "invitation" });
}
function reason(e: unknown) {
  return typeof e === "string" ? e : "The desktop request failed. Check your installation.";
}
function useTask() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const lock = useRef(false);
  async function run(fn: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setNotice("");
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(reason(e));
    } finally {
      setBusy(false);
      lock.current = false;
    }
  }
  const feedback = (
    <>
      {busy && <p role="status">Working…</p>}
      {error && <p role="alert">{error}</p>}
      {notice && <p role="status">{notice}</p>}
    </>
  );
  return { run, busy, feedback, setNotice };
}
function External({ page, children }: { page: string; children: string }) {
  const [error, setError] = useState("");
  return (
    <>
      <button
        type="button"
        className="secondary"
        onClick={() => void call({ action: "open", page }).catch((e) => setError(reason(e)))}
      >
        {children} ↗
      </button>
      {error && <p role="alert">{error}</p>}
    </>
  );
}

type GroupData = {
  file: string;
  values: Record<string, string>;
  revision: string;
  writable: boolean;
  restore?: string;
  controls?: Controls;
  filters?: string[];
  curves: string[];
  conflict?: string;
  pending: boolean;
};
const groups: Record<string, string> = {
  controls: "Wheel & FFB",
  feedback: "LUT & gamma",
  assists: "Assists",
  audio: "Audio",
  video: "Video",
  exposure: "Exposure",
};
const labels: Record<string, string> = {
  "STEER.LOCK": "Steering lock (°)",
  "STEER.FF_GAIN": "FFB gain",
  "STEER.FILTER_FF": "Filter",
  "FF_TWEAKS.MIN_FF": "Minimum force",
  "FF_ENHANCEMENT.CURBS": "Kerbs",
  "FF_ENHANCEMENT.ROAD": "Road",
  "FF_ENHANCEMENT.SLIPS": "Slip",
  "FF_ENHANCEMENT.ABS": "ABS effect",
  "FF_ENHANCEMENT_2.UNDERSTEER": "Enhanced understeer",
  "BRAKES.GAMMA": "Brake gamma",
  "GAMMA.VALUE": "Gamma",
  "BASIC.ENABLED": "Module enabled",
  "ASSISTS.ABS": "ABS",
  "VIDEO.VSYNC": "VSync",
  "AUTO_EXPOSURE.ENABLED": "Auto exposure",
  "AUTO_EXPOSURE.TARGET": "Target brightness",
  "TONEMAPPING.EXPOSURE": "Manual exposure",
  "EFFECTS.FXAA": "FXAA",
  "LEVELS.UISOUNDS": "Interface sounds",
};
const limits: Record<string, number[]> = {
  "STEER.LOCK": [90, 1080, 1],
  "BRAKES.GAMMA": [0.5, 4, 0.01],
  "GAMMA.VALUE": [0.5, 4, 0.01],
  "AUTO_EXPOSURE.TARGET": [0.01, 1, 0.01],
  "TONEMAPPING.EXPOSURE": [0.01, 2, 0.01],

  "ASSISTS.STABILITY_CONTROL": [0, 100, 1],
};
function Field({ id, value, set }: { id: string; value: string; set: (v: string) => void }) {
  const title =
    labels[id] ??
    id
      .split(".")[1]
      .toLowerCase()
      .replaceAll("_", " ")
      .replace(/^./, (c) => c.toUpperCase());
  const percent = /^(LEVELS\.|FF_ENHANCEMENT\.|STEER\.(FF_GAIN|FILTER_FF)|FF_TWEAKS\.MIN_FF)/.test(
    id,
  );
  const list = ["ASSISTS.ABS", "ASSISTS.TRACTION_CONTROL"].includes(id)
    ? ["Off", "On", "Factory"]
    : ["Off", "On"];
  const range = limits[id];
  return (
    <label>
      {title}
      {percent ? (
        <>
          <output>{Math.round(Number(value) * 100)}%</output>
          <input
            type="range"
            min={0}
            max={100}
            step={1}
            value={Math.round(Number(value) * 100)}
            onChange={(e) => set(String(Number(e.target.value) / 100))}
          />
        </>
      ) : range ? (
        <input
          type="number"
          min={range[0]}
          max={range[1]}
          step={range[2]}
          value={value}
          onChange={(e) => set(e.target.value)}
        />
      ) : (
        <select value={value} onChange={(e) => set(e.target.value)}>
          {list.map((option, i) => (
            <option key={option} value={i}>
              {option}
            </option>
          ))}
        </select>
      )}
    </label>
  );
}
export function parseCurve(text: string) {
  const points: number[][] = [];
  for (const line of text
    .split(/\r?\n/)
    .map((v) => v.trim())
    .filter((v) => v && !/^[;#]/.test(v))) {
    const parts = line.split("|");
    const [x, y] = parts.map(Number);
    const last = points.at(-1);
    if (
      parts.length !== 2 ||
      parts.some((v) => !v.trim()) ||
      ![x, y].every((v) => Number.isFinite(v) && v >= 0 && v <= 1) ||
      (last ? x <= last[0] || y < last[1] : x !== 0) ||
      points.length >= 4096
    )
      throw new Error("Invalid curve");
    points.push([x, y]);
  }
  if (points.length < 2 || points.at(-1)?.[0] !== 1) throw new Error("Incomplete curve");
  return points;
}
function Chart({ points }: { points: number[][] }) {
  return (
    <figure>
      <svg viewBox="0 0 400 150" role="img" aria-label="Input force versus output force">
        <path d="M0 0 V150 H400 M0 150 L400 0" fill="none" stroke="#707788" strokeDasharray="5 4" />
        <polyline
          fill="none"
          stroke="var(--accent)"
          strokeWidth="3"
          points={points.map(([x, y]) => [x * 400, 150 - y * 150].join(",")).join(" ")}
        />
      </svg>
      <figcaption>{points.length} points · Input → Output · Dashed line is linear</figcaption>
    </figure>
  );
}
function setting<T>(group: string, operation: string, extra: Record<string, unknown> = {}) {
  return call<T>({ action: "settings", group, request: { operation, ...extra } });
}
function Editor({ group }: { group: string }) {
  const { run, busy, feedback, setNotice } = useTask();
  const query = useQuery({
    queryKey: ["settings", group],
    queryFn: () => setting<GroupData>(group, "load"),
    retry: false,
    refetchOnWindowFocus: false,
    staleTime: 0,
    gcTime: 0,
    networkMode: "always",
  });
  const [changes, setChanges] = useState<Record<string, string>>({});
  const [imported, setImported] = useState<{ name: string; text: string; points: number[][] }>();
  const [restore, setRestore] = useState(false);
  const data = query.data;
  const values = { ...data?.values, ...changes };
  const file = values["LUT.CURVE"];
  const enabled = values["HEADER.ENABLED"] === "1";
  const mode = enabled ? values["HEADER.TYPE"] : "OFF";
  const lut = useQuery({
    queryKey: ["curve", file],
    queryFn: () => setting<number[][]>("feedback", "curve", { name: file }),
    enabled: group === "feedback" && !!file && !imported && mode === "LUT",
    retry: false,
    networkMode: "always",
  });
  async function reload() {
    setChanges({});
    setImported(undefined);
    setRestore(false);
    await query.refetch();
  }
  if (!data || query.error)
    return (
      <>
        <p role="status">{query.error ? reason(query.error) : "Reading settings…"}</p>
        <button onClick={() => void reload()}>Reload</button>
      </>
    );
  const disabled = busy || !data.writable || data.pending;
  const change = (key: string, value: string) =>
    setChanges((old) => {
      const next = { ...old, [key]: value };
      if (value === data.values[key]) delete next[key];
      return next;
    });
  const points = imported?.points ?? lut.data;
  const wheel =
    values["HEADER.INPUT_METHOD"] === "WHEEL" &&
    ["STEER", "THROTTLE", "BRAKES"].every((k) =>
      ["JOY", "AXLE"].every((v) => Number(values[k + "." + v]) >= 0),
    );
  const setMode = (v: string) => {
    setImported(undefined);
    setChanges(
      v === "OFF" ? { "HEADER.ENABLED": "0" } : { "HEADER.TYPE": v, "HEADER.ENABLED": "1" },
    );
  };
  return (
    <>
      <div className="toolbar">
        <strong>{data.file}</strong>
        <button className="secondary" disabled={busy} onClick={() => void reload()}>
          Reload
        </button>
      </div>
      {!data.writable && (
        <p className="warning">
          Read only. Exit Assetto Corsa and its launcher and resolve any pending session, then
          reload.
        </p>
      )}
      {data.conflict && <p role="alert">{data.conflict}</p>}
      {data.pending && <p role="alert">An interrupted edit needs recovery.</p>}
      {group === "controls" && (
        <>
          <p>
            Input · {values["HEADER.INPUT_METHOD"]} ·{" "}
            {wheel
              ? "Wheel and pedal axes assigned"
              : "Map the wheel, accelerator and brake in the official launcher first."}
          </p>
          <p>
            Check rotation and pedal travel before driving. Start with low force and keep hands
            clear during calibration.
          </p>
          <External page="wheel">Open Oversteer</External>
        </>
      )}
      {group === "exposure" && (
        <p>
          Saving edits the selected post-processing filter for every session using it. Lower target
          brightness with auto exposure on, or adjust manual exposure with it off.
        </p>
      )}
      {group === "exposure" && !Object.keys(values).length && (
        <p>This filter has no supported exposure settings.</p>
      )}
      <fieldset disabled={disabled}>
        {modules[group] ? (
          <Csp group={group} controls={data.controls ?? {}} values={values} change={change} />
        ) : group === "video" ? (
          <Video key={data.revision} values={values} change={change} filters={data.filters ?? []} />
        ) : group === "feedback" ? (
          <>
            <label>
              Force feedback processing
              <select value={mode} onChange={(e) => setMode(e.target.value)}>
                <option value="OFF">Off</option>
                <option value="GAMMA">Gamma</option>
                <option value="LUT">LUT file</option>
              </select>
            </label>
            {mode === "GAMMA" && (
              <Field
                id="GAMMA.VALUE"
                value={values["GAMMA.VALUE"]}
                set={(v) => change("GAMMA.VALUE", v)}
              />
            )}
            {mode === "LUT" && (
              <>
                <div className="tuneGrid">
                  <label>
                    Installed LUT
                    <select
                      value={imported ? "" : file}
                      onChange={(e) => {
                        setImported(undefined);
                        change("LUT.CURVE", e.target.value);
                      }}
                    >
                      <option value="" disabled>
                        Select a curve
                      </option>
                      {data.curves.map((n) => (
                        <option key={n}>{n}</option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Import .lut
                    <input
                      type="file"
                      accept=".lut"
                      onChange={(e) => {
                        const f = e.target.files?.[0];
                        e.target.value = "";
                        if (!f) return;
                        void run(async () => {
                          setImported(undefined);
                          if (!/\.lut$/i.test(f.name) || f.size > 131072)
                            throw "Choose a LUT smaller than 128 KiB.";
                          const text = await f.text();
                          try {
                            setImported({ name: f.name, text, points: parseCurve(text) });
                          } catch {
                            throw "Use increasing input|output pairs from 0 to 1 with non-decreasing output.";
                          }
                        });
                      }}
                    />
                  </label>
                </div>
                {imported && <p>{imported.name} · A separate copy will be saved in cfg.</p>}
                {points ? (
                  <Chart points={points} />
                ) : (
                  lut.error && <p role="alert">{reason(lut.error)}</p>
                )}
              </>
            )}
          </>
        ) : (
          <div className="tuneGrid">
            {Object.entries(values)
              .filter(
                ([key]) =>
                  !key.endsWith(".JOY") && !key.endsWith(".AXLE") && !key.startsWith("HEADER."),
              )
              .map(([id, value]) => (
                <Field key={id} id={id} value={value} set={(v) => change(id, v)} />
              ))}
          </div>
        )}
      </fieldset>
      {group === "assists" && <p>Online events may override driving assists.</p>}
      {feedback}
      <div className="driveActions">
        <button
          disabled={
            disabled ||
            changes["VIDEO.FPS_CAP_MS"] === "" ||
            (!Object.keys(changes).length && !imported) ||
            (mode === "LUT" && !points)
          }
          onClick={() =>
            void run(async () => {
              await setting(group, "save", {
                changes,
                revision: data.revision,
                curve: imported?.text,
              });
              await reload();
              setNotice("Saved with a private backup.");
            })
          }
        >
          Back up & save
        </button>
        {data.restore && (
          <button
            className="secondary"
            disabled={busy || !data.writable}
            onClick={() => setRestore(true)}
          >
            Restore backup
          </button>
        )}
      </div>
      {restore && (
        <div className="driveActions">
          <button
            disabled={busy || !data.writable}
            onClick={() =>
              void run(async () => {
                await setting(group, "restore", { key: data.restore });
                await reload();
                setNotice("Previous file restored.");
              })
            }
          >
            Confirm restore of {data.file}
          </button>
          <button className="secondary" onClick={() => setRestore(false)}>
            Cancel
          </button>
        </div>
      )}
    </>
  );
}
export function Settings({ csp = false }: { csp?: boolean }) {
  const tabs = csp ? modules : { ...groups, driver: "Online driver", csp: "Custom Shaders Patch" };
  const [group, setGroup] = useState(Object.keys(tabs)[0]);
  return (
    <section className="garage">
      <h2>{csp ? "Custom Shaders Patch" : "Assetto Corsa settings"}</h2>
      {csp ? (
        <label>
          Module
          <select value={group} onChange={(e) => setGroup(e.target.value)}>
            {Object.entries(modules).map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        </label>
      ) : (
        <div className="segmented">
          {Object.entries(tabs).map(([id, title]) => (
            <button key={id} aria-pressed={id === group} onClick={() => setGroup(id)}>
              {title}
            </button>
          ))}
        </div>
      )}
      {group === "driver" ? (
        <DriverProfile />
      ) : group === "csp" ? (
        <Settings csp />
      ) : (
        <Editor key={group} group={group} />
      )}
    </section>
  );
}
export type Plan = {
  digest: string;
  size: number;
  files: number;
  roots: string[];
  csp: boolean;
  skipped?: string[];
  supra?: boolean;
  penalty?: boolean;
  title: string;
};
type Mods = {
  mapping?: "stock" | "patched" | "pending" | null;
  startup?: "outdated" | "failed" | null;
  build: number;
  archives: string[];
  writable: boolean;
  packages: {
    penalty?: boolean;
    active?: boolean;
    title: string;
    enabled: boolean;
    key: string;
    conflict: boolean;
    partial: boolean;
  }[];
};
export function mod<T>(operation: string, extra: Record<string, unknown> = {}) {
  return call<T>({ action: "mods", request: { operation, ...extra } });
}
export function PackageDetails({ plan }: { plan: Plan }) {
  return (
    <>
      {" "}
      <strong>{plan.title}</strong>
      <p>
        {plan.files} entries · {(plan.size / 1048576).toFixed(1)} MiB extracted
      </p>
      {plan.penalty ? (
        <p className="warning">
          Installs Real Penalty and 22 icons, backs up python.ini and enables the app. This plugin
          lets servers supply compiled code that runs on your computer. Only join servers you trust.
        </p>
      ) : (
        <code>{plan.roots.join("\n")}</code>
      )}
      {!!plan.skipped?.length && (
        <details>
          <summary>{plan.skipped.length} optional files will stay in the archive</summary>
          <code>{plan.skipped.join("\n")}</code>
        </details>
      )}
      {plan.supra && (
        <p className="warning">
          This Supra includes four Lua scripts that CSP runs for the dashboard, flags and LEDs, plus
          two texture packs. Install only if you trust the source.
        </p>
      )}
      {plan.csp && (
        <p className="warning">
          This installs third-party executable code in the game. Drive enables the Proton dwrite
          override for launches from this app. Check compatibility before racing.
        </p>
      )}
    </>
  );
}
export function ModsPanel() {
  const { busy, run, feedback, setNotice } = useTask();
  const query = useQuery({
    queryKey: ["addons"],
    queryFn: () => mod<Mods>("list"),
    retry: false,
    networkMode: "always",
  });
  const [plan, setPlan] = useState<Plan>();
  const [name, setName] = useState("official-csp");
  const data = query.data;
  async function saved() {
    setPlan(undefined);
    await query.refetch();
    setNotice("Package updated. Refresh the library for new cars and tracks.");
  }
  return (
    <>
      <section className="garage">
        <div className="toolbar">
          <h2>Install & manage mods</h2>
          <button className="secondary" disabled={busy} onClick={() => void query.refetch()}>
            Refresh packages
          </button>
        </div>
        {query.error && <p role="alert">{reason(query.error)}</p>}
        {data && (
          <>
            <p>
              {data.build
                ? "CSP build " + data.build + " detected"
                : "No active CSP installation detected"}
            </p>
            {data.build === 3465 && data.startup === "outdated" && (
              <p role="status">
                The CSP log predates your mapping change. Try offline Practice through Drive, then
                select Refresh packages to check the new log.
              </p>
            )}
            {data.build === 3465 && data.startup === "failed" && (
              <p role="alert">
                CSP failed to start under Wine. Check the in-game error dialog for the exact cause.
              </p>
            )}
            {data.mapping && (
              <div className="package">
                <strong>CSP 0.2.11 · Wine compatibility</strong>
                <p>
                  {data.mapping === "stock"
                    ? "For missing symbol errors, back up data_alt_mapping.ini and remove only the NAMES_WINE section. Try offline Practice before joining a server."
                    : data.mapping === "patched"
                      ? "Wine mapping workaround enabled. You can restore the original file below."
                      : "Finish recovering the previous mapping change."}
                </p>
                <button
                  disabled={busy || !data.writable}
                  onClick={() =>
                    void run(async () => {
                      const restore = data.mapping !== "stock";
                      await mod("wineMapping", { restore });
                      await query.refetch();
                      setNotice(
                        restore
                          ? "Original CSP mapping restored."
                          : "Wine workaround applied. Test in offline Practice.",
                      );
                    })
                  }
                >
                  {data.mapping === "stock"
                    ? "Back up & apply Wine workaround"
                    : "Restore original CSP mapping"}
                </button>
              </div>
            )}
            {!data.writable && (
              <p className="warning">
                Exit the game and official launcher before installing or changing mods.
              </p>
            )}
            <p>
              Drop ZIP or 7z files anywhere in the app to scan them. You can also choose an archive
              from Downloads or the official CSP release below.
            </p>
            <div className="tuneGrid">
              <label>
                Package
                <select
                  disabled={busy}
                  value={name}
                  onChange={(e) => {
                    setName(e.target.value);
                    setPlan(undefined);
                  }}
                >
                  <option value="official-csp">
                    Custom Shaders Patch 0.2.11 · Official download
                  </option>
                  {data.archives.map((a) => (
                    <option key={a}>{a}</option>
                  ))}
                </select>
              </label>
              <button
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    setPlan(undefined);
                    setPlan(await mod<Plan>("inspect", { name }));
                  })
                }
              >
                {name === "official-csp" ? "Download & inspect CSP" : "Inspect archive"}
              </button>
            </div>
            {plan && (
              <div className="package">
                <PackageDetails plan={plan} />
                <div className="driveActions">
                  <button
                    disabled={busy || !data.writable}
                    onClick={() =>
                      void run(async () => {
                        await mod("install", { name, digest: plan.digest });
                        await saved();
                      })
                    }
                  >
                    Install & enable
                  </button>
                  <button className="secondary" disabled={busy} onClick={() => setPlan(undefined)}>
                    Cancel
                  </button>
                </div>
              </div>
            )}
            {feedback}
            {data.packages.map((p) => (
              <div className="toolbar package" key={p.key}>
                <strong>{p.title}</strong>
                {p.penalty && (
                  <p>
                    {p.active ? "Enabled in python.ini" : "Inactive"} · Servers can supply
                    executable code. Only join trusted servers.
                  </p>
                )}
                {p.conflict ? (
                  <p>External change detected. Review files before proceeding.</p>
                ) : (
                  <button
                    disabled={busy || !data.writable}
                    onClick={() =>
                      void run(async () => {
                        await mod("toggle", { key: p.key, enabled: !p.enabled });
                        await saved();
                      })
                    }
                  >
                    {p.partial ? "Resume install" : p.enabled ? "Disable" : "Enable"}
                  </button>
                )}
              </div>
            ))}
            <p>
              Disabling moves the managed files out of the active game folders. Re-enable to restore
              them.
            </p>
          </>
        )}
      </section>
      {!!data?.build && <Settings csp />}
    </>
  );
}
type Server = {
  name: string;
  ip: string;
  http: number;
  cars: string[];
  track: string;
  installed: boolean;
  build: number;
  localBuild: number;
  penaltyActive?: boolean;
  password: boolean;
  pickup: boolean;
  clients: number;
  capacity: number;
  fingerprint: string;
};
export function Online({
  initial,
  remember,
  library,
  generation,
  confirmed,
  mods,
}: {
  initial: string;
  remember?: (link: string) => void;
  library: Library;
  generation: number;
  confirmed: boolean;
  mods: () => void;
}) {
  const client = useQueryClient();
  const { busy, run, feedback, setNotice } = useTask();
  const [link, setLink] = useState(initial);
  const [server, setServer] = useState<Server>();
  const [car, setCar] = useState("");
  const [skin, setSkin] = useState("");
  const [profile] = useState(readDriver);
  const [driver, setDriver] = useState(profile.driver);
  const [guid, setGuid] = useState(profile.guid);
  const [password, setPassword] = useState("");
  const [lookup, setLookup] = useState("");
  const [retry, setRetry] = useState(0);
  const typed = useRef(false);
  useEffect(() => {
    if (initial && !typed.current) setLink(initial);
  }, [initial]);
  useEffect(() => {
    if (!link.trim()) return;
    let active = true;
    const timer = setTimeout(async () => {
      setLookup("Checking server…");
      try {
        const result = await call<Server>({ action: "server", generation, link: link.trim() });
        if (!active) return;
        typed.current = true;
        remember?.(`acmanager://race/online/join?ip=${result.ip}&httpPort=${result.http}`);
        const available = library.cars.filter(
          (c) => result.cars.includes(c.id) && c.children?.length,
        );
        let preferred, paint;
        try {
          const saved = JSON.parse(localStorage.getItem("onlineCar") ?? "null");
          preferred = available.find((c) => c.id === saved?.car);
          paint = preferred?.children?.find((s) => s.id === saved?.skin);
        } catch {
          /* Local storage is optional. */
        }
        const choice = preferred ?? available[0];
        setCar(choice?.id ?? result.cars[0] ?? "");
        setSkin(paint?.id ?? choice?.children?.[0]?.id ?? "");
        setLookup("");
        setServer(result);
      } catch (e) {
        if (active) setLookup(reason(e));
      }
    }, 350);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [link, generation, library, remember, retry]);
  const [submitted, setSubmitted] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const cancelled = useRef(false);
  useEffect(
    () => () => {
      cancelled.current = true;
    },
    [],
  );
  async function awaitLauncher() {
    cancelled.current = false;
    setWaiting(true);
    try {
      const since = await call<number>({ action: "prepareJoin" });
      const end = performance.now() + 90000;
      while (!cancelled.current && performance.now() < end) {
        if (await call<boolean>({ action: "launcherReady", since })) return !cancelled.current;
        await new Promise((resolve) => setTimeout(resolve, 750));
      }
      if (!cancelled.current)
        throw "Launcher was not ready after 90 seconds. Check Steam and the launcher, then retry.";
      return false;
    } finally {
      setWaiting(false);
    }
  }
  const installed = library.cars.find((c) => c.id === car);
  const missing = server?.cars.filter((c) => !library.cars.some((i) => i.id === c)) ?? [];
  const needCsp = server && server.build > server.localBuild;
  // This is a display hint only. The backend still requires one exact layout match.
  const lfm = server?.track.match(/^(.+)-(lfm_[a-zA-Z0-9_]+)$/);
  const hasCircuit = lfm && library.tracks.some((track) => track.id === lfm[1]);
  function select(id: string) {
    setCar(id);
    setSkin(library.cars.find((c) => c.id === id)?.children?.[0]?.id ?? "");
  }
  const allowed =
    confirmed && server?.pickup && !needCsp && server.installed && !missing.length && !!skin;
  return (
    <section className="garage">
      <div className="toolbar">
        <h2>Online · Join a server</h2>
        <span className="eyebrow">Assetto Corsa</span>
      </div>
      <p>Paste a trusted invite. Automatic lookup shares your IP with the server.</p>
      <div className="invite">
        <label>
          Invitation
          <input
            type="text"
            placeholder="https://acstuff.ru/s/q:race/online/join?…"
            disabled={busy}
            value={link}
            onChange={(e) => {
              typed.current = true;
              remember?.("");
              setSubmitted(false);
              setLookup("");
              setLink(e.target.value);
              setServer(undefined);
              setPassword("");
            }}
          />
        </label>
      </div>
      {lookup && (
        <p role="status">
          {lookup}{" "}
          {lookup !== "Checking server…" && (
            <button className="secondary" onClick={() => setRetry((n) => n + 1)}>
              Retry
            </button>
          )}
        </p>
      )}
      {server && (
        <div className="package">
          <div className="toolbar">
            <strong>
              <bdi>{server.name}</bdi>
            </strong>
            <span>
              {server.clients} / {server.capacity} drivers
            </span>
          </div>
          <p>
            {server.ip} · HTTP {server.http} ·{" "}
            {server.password ? "Password required" : "No password"} ·{" "}
            {server.pickup ? "Direct join" : "Booking required"}
          </p>
          {lfm ? (
            <>
              <p>
                Track · {lfm[1]} · Layout · {lfm[2]} ·{" "}
                {server.installed
                  ? "Installed"
                  : hasCircuit
                    ? "Layout missing or ambiguous"
                    : "Track missing"}
              </p>
              {!server.installed && (
                <div className="warning">
                  <p>
                    Get the exact track package from your LFM series under DLC/content. Select its
                    ZIP or 7z in Mods, install it, refresh the library and check the server again.
                  </p>
                  <External page="races">Open LFM series</External>
                </div>
              )}
            </>
          ) : (
            <p>
              Track · {server.track} ·{" "}
              {server.installed ? "Installed" : "Missing or ambiguous layout"}
            </p>
          )}
          <p>
            Cars ·{" "}
            {missing.length ? "Missing " + missing.join(", ") : "All listed car folders found"}
          </p>
          <p>
            CSP ·{" "}
            {server.build
              ? "Requires build " +
                server.build +
                " · " +
                (server.localBuild ? "Detected " + server.localBuild : "Not detected")
              : "No minimum build advertised"}
          </p>
          {(lfm || server.penaltyActive) && (
            <p>
              Real Penalty ·{" "}
              {server.penaltyActive
                ? "Enabled in python.ini. Only join trusted servers. They can supply executable code."
                : "Not detected as active. Check your event requirements before joining."}
            </p>
          )}
          {(!server.installed || !!missing.length || needCsp || (lfm && !server.penaltyActive)) && (
            <button className="secondary" onClick={mods}>
              Manage required mods
            </button>
          )}
          {!server.pickup && (
            <p>
              Use the event organizer’s booking process first. This app supports direct join only.
            </p>
          )}
          <div className="tuneGrid">
            <label>
              Registered car
              <select disabled={busy} value={car} onChange={(e) => select(e.target.value)}>
                {server.cars.map((id) => (
                  <option key={id} value={id}>
                    {library.cars.find((c) => c.id === id)?.name ?? id}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Skin
              <select
                disabled={busy}
                value={skin}
                onChange={(e) => {
                  setSkin(e.target.value);
                }}
              >
                {installed?.children?.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name} · {s.id}
                  </option>
                ))}
              </select>
            </label>
          </div>
          {allowed && (
            <>
              <div className="tuneGrid">
                <label>
                  Driver name
                  <input
                    disabled={busy}
                    value={driver}
                    maxLength={64}
                    autoComplete="off"
                    onChange={(e) => {
                      setDriver(e.target.value);
                    }}
                  />
                </label>
                <label>
                  SteamID64
                  <input
                    placeholder="17 digits"
                    inputMode="numeric"
                    autoComplete="off"
                    maxLength={17}
                    disabled={busy}
                    value={guid}
                    onChange={(e) => {
                      setGuid(e.target.value);
                    }}
                  />
                </label>
                {server.password && (
                  <label>
                    Server password
                    <input
                      type="password"
                      autoComplete="off"
                      disabled={busy}
                      value={password}
                      onChange={(e) => {
                        setPassword(e.target.value);
                      }}
                    />
                  </label>
                )}
              </div>
              <button
                disabled={
                  submitted ||
                  busy ||
                  !driver.trim() ||
                  !/^7656\d{13}$/.test(guid) ||
                  (server.password && !password)
                }
                onClick={() =>
                  void run(async () => {
                    try {
                      if (!(await awaitLauncher())) {
                        setNotice("Join cancelled. Steam may still open the launcher.");
                        return;
                      }
                      await call({
                        action: "join",
                        generation,
                        join: {
                          link,
                          fingerprint: server.fingerprint,
                          car,
                          skin,
                          driver,
                          guid,
                          password,
                        },
                      });
                      try {
                        localStorage.setItem("onlineCar", JSON.stringify({ car, skin }));
                      } catch {
                        /* Optional preference. */
                      }
                      setSubmitted(true);
                      setNotice(
                        "Join requested. Verify the connection in game. Open Drive for recovery.",
                      );
                    } finally {
                      setPassword("");
                      await client.invalidateQueries({ queryKey: ["practice"] });
                    }
                  })
                }
              >
                {waiting ? "Waiting for Assetto Corsa…" : "Join server"}
              </button>
              {waiting && (
                <button
                  className="secondary"
                  onClick={() => {
                    cancelled.current = true;
                  }}
                >
                  Cancel join
                </button>
              )}
            </>
          )}
          {!confirmed && <p>Complete setup in Settings before joining.</p>}
        </div>
      )}
      {feedback}
    </section>
  );
}
