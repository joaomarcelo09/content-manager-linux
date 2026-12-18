import { useState } from "react";
export const modules: Record<string, string> = {
  smartShadows: "Smart Shadows",
  extraFx: "Extra FX",
  grassFx: "Grass FX",
  lightingFx: "Lighting FX",
  weatherFx: "Weather FX",
  graphics: "Graphics adjustments",
  general: "General optimizations",
  particlesFx: "Particles FX",
  reflectionsFx: "Reflections FX",
  smartMirror: "Smart Mirror",
  fakeShadowsFx: "Fake Shadows FX",
  ffbTweaks: "FFB Tweaks",
  tyresFx: "Tyres FX",
  windscreenFx: "Windscreen FX",
  brakediscFx: "Brake Disc FX",
  neck: "Neck FX",
  trackAdjustments: "Track adjustments",
  gui: "GUI",
  dxgiTweaks: "DXGI",
};
export type Controls = Record<
  string,
  { default: string; spec: string; description: string; hint: string }
>;
const notes: Record<string, string> = {
  extraFx: "Screen-space effects can lower frame rates on integrated graphics.",
  grassFx: "Lower quality and disable grass shadows to reduce GPU load.",
  smartShadows: "Shorter shadow distances can help in crowded races.",
  lightingFx: "Brightness changes dynamic lighting. Test in daylight and at night.",
  dxgiTweaks: "Some DirectX options may have no effect under Proton. Test changes offline.",
  ffbTweaks: "Start with low wheel gain when testing force feedback changes.",
};
function readable(name: string) {
  return name
    .replaceAll("_", " ")
    .toLowerCase()
    .replace(/^./, (s) => s.toUpperCase());
}
export function Csp({
  group,
  values,
  controls,
  change,
}: {
  group: string;
  values: Record<string, string>;
  controls: Controls;
  change: (id: string, value: string) => void;
}) {
  const [search, setSearch] = useState("");
  const ids = Object.keys(values).filter((id) => controls[id]);
  const visible = ids.filter((id) =>
    [id, readable(id), controls[id].description, controls[id].hint]
      .join(" ")
      .toLowerCase()
      .includes(search.trim().toLowerCase()),
  );
  const sections = Array.from(new Set(visible.map((id) => id.split(".")[0])));
  return (
    <>
      <h3>
        {modules[group]} · {ids.length} settings
      </h3>
      {notes[group] && <p>{notes[group]}</p>}
      <div className="toolbar">
        <label>
          Search this module
          <input type="search" value={search} onChange={(e) => setSearch(e.target.value)} />
        </label>
        <button
          className="secondary"
          onClick={() => ids.forEach((id) => change(id, controls[id].default))}
        >
          Load module defaults
        </button>
      </div>
      {!visible.length && <p>No matching controls.</p>}
      {sections.map((section) => (
        <div key={section} className="package">
          <h4>{readable(section)}</h4>
          <div className="tuneGrid cspFields">
            {visible
              .filter((id) => id.startsWith(section + "."))
              .map((id) => {
                const { description, hint, spec, default: original } = controls[id];
                const title = description.split(" (")[0] || readable(id.split(".")[1]);
                const value = values[id];
                const [low, high, step] = spec.split(":").map(Number);
                const options = spec.split(",");
                const binary = spec === "0,1" && hint.startsWith("1 or 0");
                const optionsText = hint
                  .split(" · ")[0]
                  .split(",")
                  .map((s) => s.trim());
                return (
                  <div key={id} className="cspField">
                    <label title={id}>
                      {title}
                      {spec.includes(":") ? (
                        <>
                          <output>{value}</output>
                          <input
                            type="range"
                            aria-label={title}
                            value={value}
                            min={low}
                            max={high}
                            step={step || Math.min(0.01, (high - low) / 100)}
                            onChange={(e) => change(id, e.target.value)}
                          />
                        </>
                      ) : (
                        <select value={value} onChange={(e) => change(id, e.target.value)}>
                          {!options.includes(value) && (
                            <option value={value}>{value} (current)</option>
                          )}
                          {options.map((item, i) => (
                            <option key={item} value={item}>
                              {binary
                                ? item === "1"
                                  ? "On"
                                  : "Off"
                                : optionsText.length === options.length
                                  ? optionsText[i]
                                  : item}
                            </option>
                          ))}
                        </select>
                      )}
                    </label>
                    {description.includes(" (") && (
                      <small>{description.slice(title.length + 2).replace(/\)$/, "")}</small>
                    )}
                    {hint.includes(" · ") && (
                      <small>{hint.split(" · ").slice(1).join(" · ")}</small>
                    )}
                    <button
                      className="secondary"
                      disabled={value === original}
                      onClick={() => change(id, original)}
                    >
                      Default · {original}
                    </button>
                  </div>
                );
              })}
          </div>
        </div>
      ))}
    </>
  );
}
