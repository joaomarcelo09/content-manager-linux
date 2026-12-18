import { VideoPresets } from "./VideoPresets";
import { useState } from "react";
type Values = Record<string, string>;
export const resolutions = [
  "1280×720",
  "1366×768",
  "1600×900",
  "1920×1080",
  "2560×1080",
  "2560×1440",
  "3440×1440",
  "3840×2160",
];
const caps = [0, 30, 40, 45, 60, 75, 90, 120, 144, 165, 200];
const levels = "0 1 2 3 4 5";
const switches = "Off On";
const graphics: Record<string, [string, string, string?][]> = {
  Rendering: [
    ["VIDEO.AASAMPLES", "MSAA", "1 2 4"],
    ["VIDEO.ANISOTROPIC", "Anisotropic filtering", "0 2 4 8 16"],
    ["EFFECTS.FXAA", "FXAA quality", levels + " 6"],
    ["ASSETTOCORSA.WORLD_DETAIL", "World detail", levels],
    ["VIDEO.SHADOW_MAP_SIZE", "Shadow resolution", "512 1024 2048 4096"],
    ["EFFECTS.SMOKE", "Smoke", levels],
    ["EFFECTS.MOTION_BLUR", "Motion blur", "0 1 2 3 4 5 6 7 8 9 10 11 12"],
  ],
  "Mirrors & reflections": [
    ["MIRROR.SIZE", "Mirror resolution", "0 512 1024"],
    ["MIRROR.HQ", "High quality mirrors"],
    ["EFFECTS.RENDER_SMOKE_IN_MIRROR", "Smoke in mirrors"],
    ["CUBEMAP.SIZE", "Reflection resolution", "0 512 1024 2048"],
    ["CUBEMAP.FACES_PER_FRAME", "Reflection faces per frame", levels + " 6"],
  ],
  "Post-processing": [
    ["POST_PROCESS.ENABLED", "Post-processing"],
    ["POST_PROCESS.QUALITY", "Quality", levels],
    ["POST_PROCESS.FXAA", "Post-process FXAA"],
    ["POST_PROCESS.GLARE", "Glare", levels],
    ["POST_PROCESS.DOF", "Depth of field", levels],
    ["POST_PROCESS.HEAT_SHIMMER", "Heat shimmer"],
    ["POST_PROCESS.RAYS_OF_GOD", "Sun rays"],
  ],
  Cockpit: [
    ["ASSETTOCORSA.HIDE_ARMS", "Hide arms"],
    ["ASSETTOCORSA.HIDE_STEER", "Hide steering wheel"],
  ],
};
export function Video({
  values: v,
  change,
  filters,
}: {
  values: Values;
  change: (id: string, val: string) => void;
  filters: string[];
}) {
  const resolution = v["VIDEO.WIDTH"] + "×" + v["VIDEO.HEIGHT"];
  const cap = Number(v["VIDEO.FPS_CAP_MS"]);
  const fps = cap ? Math.round(1000 / cap) : 0;
  const [custom, setCustom] = useState(!caps.includes(fps));
  const [presetVersion, bump] = useState(0);
  function setFps(n: number) {
    change("VIDEO.FPS_CAP_MS", n === 0 ? "0" : (1000 / n).toFixed(6));
  }
  function field(id: string, title: string, options = switches, fallback = "0") {
    const current = v[id] ?? fallback;
    const items = options.split(" ");
    const keys = options === switches ? ["0", "1"] : items;
    return (
      <label key={id}>
        {title}
        <select value={current} onChange={(e) => change(id, e.target.value)}>
          {!keys.includes(current) && <option value={current}>{current} (current)</option>}
          {items.map((item, i) => (
            <option key={item} value={keys[i]}>
              {item}
            </option>
          ))}
        </select>
      </label>
    );
  }
  return (
    <>
      <VideoPresets
        filters={filters}
        values={{
          "CM_LINUX.SCALER": "stretch",
          "CM_LINUX.WINDOW": "fullscreen",
          "CM_LINUX.FILTER": "linear",
          "CM_LINUX.REFRESH": "0",
          ...v,
        }}
        stage={(edits) => {
          bump((n) => n + 1);
          for (const [k, val] of Object.entries(edits)) change(k, val);
          if ("VIDEO.FPS_CAP_MS" in edits)
            setCustom(
              !caps.includes(Math.round(1000 / Number(edits["VIDEO.FPS_CAP_MS"] || 0))) &&
                Number(edits["VIDEO.FPS_CAP_MS"]) > 0,
            );
        }}
      />
      <h3>Display</h3>
      <div className="tuneGrid">
        <label>
          Resolution
          <select
            value={resolution}
            onChange={(e) => {
              const [w, h] = e.target.value.split("×");
              change("VIDEO.WIDTH", w);
              change("VIDEO.HEIGHT", h);
            }}
          >
            {Array.from(new Set([...resolutions, resolution])).map((r) => (
              <option key={r}>{r}</option>
            ))}
          </select>
        </label>
        <label>
          FPS limit
          <select
            value={custom ? "custom" : fps}
            onChange={(e) => {
              const next = e.target.value;
              setCustom(next === "custom");
              if (next !== "custom") setFps(Number(next));
              else if (!fps) setFps(40);
            }}
          >
            {caps.map((n) => (
              <option key={n} value={n}>
                {n || "Unlimited"}
              </option>
            ))}
            <option value="custom">Custom</option>
          </select>
        </label>
        {custom && (
          <label>
            Custom FPS (30–200)
            <input
              type="number"
              min={30}
              max={200}
              defaultValue={fps}
              key={presetVersion}
              onChange={(e) => {
                const n = e.target.valueAsNumber;
                if (Number.isInteger(n) && n >= 30 && n <= 200) setFps(n);
                else change("VIDEO.FPS_CAP_MS", "");
              }}
            />
          </label>
        )}
        {field("VIDEO.VSYNC", "VSync")}
        {field("VIDEO.FULLSCREEN", "Game fullscreen")}
      </div>
      <h3>Gamescope</h3>
      <div className="tuneGrid">
        {field("CM_LINUX.WINDOW", "Window mode", "fullscreen borderless windowed", "fullscreen")}
        {field("CM_LINUX.SCALER", "Scaling", "stretch fit fill integer auto", "stretch")}
        {field("CM_LINUX.FILTER", "Scaling filter", "linear nearest fsr nis", "linear")}
        {field(
          "CM_LINUX.REFRESH",
          "Virtual refresh (Hz, 0 = automatic)",
          "0 60 75 90 100 120 144 165 240",
        )}
      </div>
      <p>
        Stretch fills the display. Fit preserves proportions. Fill crops the image. Restart the AC
        launcher after saving.
      </p>
      {Object.entries(graphics).map(([title, fields]) => (
        <details className="package" key={title}>
          <summary>{title}</summary>
          <div className="tuneGrid">
            {title === "Post-processing" && (
              <>
                <label>
                  Filter
                  <select
                    value={v["POST_PROCESS.FILTER"] ?? ""}
                    onChange={(e) => change("POST_PROCESS.FILTER", e.target.value)}
                  >
                    {Array.from(new Set([v["POST_PROCESS.FILTER"] ?? "", ...filters])).map((f) => (
                      <option key={f} value={f}>
                        {f || "Choose a filter"}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  Saturation · {v["SATURATION.LEVEL"] ?? 100}%
                  <input
                    type="range"
                    min="0"
                    max="120"
                    value={v["SATURATION.LEVEL"] ?? 100}
                    onChange={(e) => change("SATURATION.LEVEL", e.target.value)}
                  />
                </label>
              </>
            )}
            {fields.filter(([id]) => id in v).map((args) => field(...args))}
          </div>
        </details>
      ))}
    </>
  );
}
