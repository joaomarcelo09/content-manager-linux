import { useState } from "react";
type Values = Record<string, string>;
const profiles: Record<string, number[]> = {
  Performance: [1, 2, 1, 512, 1, 0, 512, 512, 0, 0, 0],
  Balanced: [2, 4, 3, 1024, 2, 1, 512, 512, 1, 2, 1],
  Quality: [4, 8, 4, 2048, 3, 2, 1024, 1024, 1, 3, 2],
  Ultra: [4, 16, 5, 4096, 5, 4, 2048, 1024, 1, 5, 4],
  "Ryzen 5700G": [1, 4, 2, 512, 2, 0, 512, 512, 1, 1, 1],
};
const fields = [
  "VIDEO.AASAMPLES",
  "VIDEO.ANISOTROPIC",
  "ASSETTOCORSA.WORLD_DETAIL",
  "VIDEO.SHADOW_MAP_SIZE",
  "EFFECTS.SMOKE",
  "CUBEMAP.FACES_PER_FRAME",
  "CUBEMAP.SIZE",
  "MIRROR.SIZE",
  "POST_PROCESS.ENABLED",
  "POST_PROCESS.QUALITY",
  "POST_PROCESS.GLARE",
];
const storage = "cm.video.custom.v1";
export function VideoPresets({
  values,
  filters,
  stage,
}: {
  values: Values;
  filters: string[];
  stage: (values: Values) => void;
}) {
  const [note, setNote] = useState("");
  function choose(name: string) {
    const edits: Values = {};
    fields.forEach((field, i) => {
      if (field in values) edits[field] = String(profiles[name][i]);
    });
    if (name === "Ryzen 5700G") {
      Object.assign(edits, {
        "VIDEO.WIDTH": "1600",
        "VIDEO.HEIGHT": "900",
        "VIDEO.FPS_CAP_MS": "25.000000",
        "VIDEO.FULLSCREEN": "1",
        "VIDEO.VSYNC": "0",
        "CM_LINUX.WINDOW": "fullscreen",
        "CM_LINUX.SCALER": "stretch",
        "CM_LINUX.FILTER": "linear",
        "CM_LINUX.REFRESH": "0",
        "MIRROR.HQ": "0",
        "EFFECTS.MOTION_BLUR": "0",
        "EFFECTS.RENDER_SMOKE_IN_MIRROR": "0",
        "EFFECTS.FXAA": "0",
        "POST_PROCESS.FXAA": "1",
        "POST_PROCESS.DOF": "0",
        "POST_PROCESS.HEAT_SHIMMER": "0",
        "POST_PROCESS.RAYS_OF_GOD": "0",
      });
      if (filters.includes("default_dark")) edits["POST_PROCESS.FILTER"] = "default_dark";
    }
    stage(edits);
    setNote(name + " loaded for review. Save to apply.");
  }
  function custom(save: boolean) {
    try {
      if (save) {
        if (values["VIDEO.FPS_CAP_MS"] === "") throw new Error();
        localStorage.setItem(storage, JSON.stringify(values));
        setNote("Custom video preset saved on this device.");
      } else {
        const data = JSON.parse(localStorage.getItem(storage) ?? "null");
        if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error();
        const edits = Object.fromEntries(
          Object.entries(data).filter(
            ([k, v]) =>
              typeof v === "string" &&
              (Object.hasOwn(values, k) ||
                [
                  "CM_LINUX.SCALER",
                  "CM_LINUX.WINDOW",
                  "CM_LINUX.REFRESH",
                  "CM_LINUX.FILTER",
                ].includes(k)) &&
              (k !== "POST_PROCESS.FILTER" || filters.includes(String(v))),
          ),
        );
        stage(edits as Values);
        setNote("Custom preset loaded for review.");
      }
    } catch {
      setNote(
        save
          ? "Could not save preset. Check values and local storage."
          : "No saved custom preset available.",
      );
    }
  }
  return (
    <>
      <h3>Graphics presets</h3>
      <div className="segmented">
        {Object.keys(profiles).map((name) => (
          <button key={name} onClick={() => choose(name)}>
            {name}
          </button>
        ))}
        <button onClick={() => custom(false)}>Load custom</button>
        <button onClick={() => custom(true)}>Save as custom</button>
      </div>
      {note && <p role="status">{note}</p>}
    </>
  );
}
