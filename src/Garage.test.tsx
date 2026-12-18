import "@testing-library/jest-dom/vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { render, screen, cleanup, fireEvent } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, afterEach, vi } from "vitest";
import { Online, parseCurve, Settings, ModsPanel } from "./Garage";
import type { Choice } from "./ipc";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});
const car: Choice = {
  name: "Example",
  id: "mx5",
  warnings: [],
  target: { kind: "car", row: 0 },
  children: [{ name: "Red", id: "red", warnings: [], target: { kind: "skin", row: 0, child: 0 } }],
};
const link = "acmanager://race/online/join?httpPort=28364&ip=217.182.198.238";
function open(node: React.ReactNode) {
  render(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);
  return userEvent.setup();
}
it("automatically checks invitations and blocks an unmet CSP requirement", async () => {
  vi.mocked(invoke).mockResolvedValue({
    name: "Test",
    cars: ["mx5"],
    track: "circuit-layout",
    installed: true,
    build: 3465,
    localBuild: 0,
    pickup: true,
  });
  const mods = vi.fn();
  const user = open(
    <Online
      initial={link}
      library={{ cars: [car], tracks: [], warnings: [] }}
      generation={1}
      confirmed
      mods={mods}
    />,
  );
  expect(invoke).not.toHaveBeenCalled();

  expect(await screen.findByText(/Requires build 3465/)).toBeVisible();
  expect(screen.queryByText("Join server")).toBeNull();
  await user.click(screen.getByText("Manage required mods"));
  expect(mods).toHaveBeenCalledOnce();
  expect(invoke).toHaveBeenCalledExactlyOnceWith("practice", {
    action: { action: "server", link, generation: 1 },
  });
});
it("requires an explicit install after the inspection", async () => {
  vi.mocked(invoke)
    .mockResolvedValueOnce({ archives: [], packages: [], writable: true, build: 0 })
    .mockResolvedValueOnce({
      title: "CSP",
      digest: "pin",
      files: 846,
      roots: ["extension", "dwrite.dll"],
      size: 100,
      csp: true,
    });
  const user = open(<ModsPanel />);
  await user.click(await screen.findByText("Download & inspect CSP"));
  expect(await screen.findByText("Install & enable")).toBeVisible();
  await user.click(screen.getByText("Cancel"));
  expect(invoke).toHaveBeenCalledTimes(2);
});
it("only saves changed wheel settings with the displayed revision", async () => {
  const read = {
    file: "controls.ini",
    values: { "STEER.FF_GAIN": "1", "HEADER.INPUT_METHOD": "KEYBOARD" },
    writable: true,
    curves: [],
    revision: "first",
  };
  vi.mocked(invoke).mockResolvedValue(read);
  const user = open(<Settings />);
  const slider = await screen.findByRole("slider");
  slider.focus();
  fireEvent.change(slider, { target: { value: "99" } });
  expect(invoke).toHaveBeenCalledOnce();
  await user.click(screen.getByText("Back up & save"));
  expect(invoke).toHaveBeenCalledWith("practice", {
    action: {
      action: "settings",
      group: "controls",
      request: {
        operation: "save",
        revision: "first",
        curve: undefined,
        changes: { "STEER.FF_GAIN": "0.99" },
      },
    },
  });
});
it("rejects unsafe curves and renders valid points", () => {
  expect(parseCurve("0|0\n0.2|0.3\n1|1")).toHaveLength(3);
  for (const invalid of [
    "0|0\n0.5|0.8\n1|0",
    "0|0\n1|NaN",
    "0|0\n0.2|0.8",
    "0|0\n1|2",
    "0|0\n0|0.4\n1|1",
  ])
    expect(() => parseCurve(invalid)).toThrow();
});
it("identifies a missing LFM track separately from its standing layout", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({
    name: "Portimao",
    cars: ["mx5"],
    track: "algarve_portimao_2023-lfm_standing",
    installed: false,
    build: 3465,
    localBuild: 3465,
    pickup: true,
    password: true,
  });
  open(
    <Online
      initial={link}
      library={{ cars: [car], tracks: [], warnings: [] }}
      generation={1}
      confirmed
      mods={vi.fn()}
    />,
  );

  expect(
    await screen.findByText(/algarve_portimao_2023 · Layout · lfm_standing · Track missing/),
  ).toBeVisible();
  expect(screen.queryByText("Join server")).toBeNull();
  expect(invoke).toHaveBeenCalledOnce();
});
it("warns that Real Penalty can run server code before enabling it", async () => {
  const name = "Real Penalty - App - v.1.05.01.zip";
  vi.mocked(invoke)
    .mockResolvedValueOnce({ archives: [name], packages: [], writable: true, build: 0 })
    .mockResolvedValueOnce({
      title: "Real Penalty 1.05.01",
      files: 50,
      roots: [],
      size: 4101969,
      penalty: true,
      csp: false,
      digest: "pinned",
    });
  const user = open(<ModsPanel />);
  await user.selectOptions(await screen.findByRole("combobox", { name: "Package" }), name);
  await user.click(screen.getByText("Inspect archive"));
  expect(await screen.findByText(/lets servers supply compiled code/)).toBeVisible();
  await user.click(screen.getByText("Cancel"));
  expect(invoke).toHaveBeenCalledTimes(2);
});
it("saves a local driver and pre-fills online entry without saving passwords", async () => {
  const store = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => store.set(k, v),
    removeItem: (k: string) => store.delete(k),
  });
  try {
    const { DriverProfile } = await import("./DriverProfile");
    const user = open(<DriverProfile />);
    await user.type(screen.getByLabelText("Driver name"), "Example");
    await user.type(screen.getByLabelText("SteamID64"), "76560000000000000");
    await user.click(screen.getByText("Save driver"));
    expect(JSON.parse([...store.values()][0])).toEqual({
      driver: "Example",
      guid: "76560000000000000",
    });
    cleanup();
    vi.mocked(invoke).mockResolvedValueOnce({
      name: "Test",
      cars: ["mx5"],
      track: "drift",
      installed: true,
      build: 0,
      localBuild: 0,
      pickup: true,
      password: true,
    });
    open(
      <Online
        initial={link}
        library={{ cars: [car], tracks: [], warnings: [] }}
        generation={1}
        confirmed
        mods={vi.fn()}
      />,
    );

    expect(await screen.findByLabelText("Driver name")).toHaveValue("Example");
    expect(screen.getByLabelText("SteamID64")).toHaveValue("76560000000000000");
    expect(screen.getByLabelText("Server password")).toHaveValue("");
    cleanup();
    open(<DriverProfile />);
    await user.click(screen.getByText("Forget driver"));
    expect(store.size).toBe(0);
  } finally {
    vi.unstubAllGlobals();
  }
});
it.each([true, false])(
  "waits for the launcher before joining and honors cancellation (cancel=%s)",
  async (cancel) => {
    let finish!: (ready: boolean) => void;
    const ready = new Promise<boolean>((resolve) => {
      finish = resolve;
    });
    vi.mocked(invoke)
      .mockResolvedValueOnce({
        name: "Test",
        cars: ["mx5"],
        track: "drift",
        installed: true,
        build: 0,
        localBuild: 0,
        pickup: true,
        password: false,
        fingerprint: "test",
      })
      .mockResolvedValueOnce(123)
      .mockReturnValueOnce(ready)
      .mockResolvedValueOnce({});
    const user = open(
      <Online
        initial={link}
        library={{ cars: [car], tracks: [], warnings: [] }}
        generation={1}
        confirmed
        mods={vi.fn()}
      />,
    );

    await user.type(await screen.findByLabelText("Driver name"), "Example");
    await user.type(screen.getByLabelText("SteamID64"), "76560000000000000");
    expect(screen.queryByRole("checkbox")).toBeNull();
    await user.click(screen.getByText("Join server"));
    expect(await screen.findByText("Cancel join")).toBeVisible();
    expect(invoke).toHaveBeenNthCalledWith(2, "practice", { action: { action: "prepareJoin" } });
    expect(invoke).toHaveBeenNthCalledWith(3, "practice", {
      action: { action: "launcherReady", since: 123 },
    });
    expect(invoke).toHaveBeenCalledTimes(3);
    if (cancel) await user.click(screen.getByText("Cancel join"));
    finish(true);
    expect(await screen.findByText(cancel ? /Join cancelled/ : /Join requested/)).toBeVisible();
    expect(invoke).toHaveBeenCalledTimes(cancel ? 3 : 4);
    if (!cancel)
      expect(invoke).toHaveBeenLastCalledWith("practice", {
        action: expect.objectContaining({ action: "join" }),
      });
  },
);

it("debounces edits, ignores old responses and never joins on paste", async () => {
  let finish!: (value: unknown) => void;
  const late = new Promise((resolve) => {
    finish = resolve;
  });
  vi.mocked(invoke)
    .mockReturnValueOnce(late)
    .mockResolvedValueOnce({
      name: "New server",
      cars: ["mx5"],
      track: "drift",
      installed: true,
      pickup: true,
    });
  open(
    <Online
      initial=""
      generation={1}
      confirmed
      mods={vi.fn()}
      library={{ cars: [car], tracks: [], warnings: [] }}
    />,
  );
  const field = screen.getByLabelText("Invitation");
  fireEvent.change(field, { target: { value: link } });
  await screen.findByText("Checking server…");
  fireEvent.change(field, { target: { value: link.replace("28364", "28365") } });
  expect(await screen.findByText("New server")).toBeVisible();
  finish({ name: "Old server", cars: ["mx5"] });
  await late;
  expect(screen.queryByText("Old server")).toBeNull();
  expect(invoke).toHaveBeenCalledTimes(2);
});
it("saves the selected resolution, scaling and 40 FPS as a 25 ms interval", async () => {
  vi.mocked(invoke).mockResolvedValue({
    file: "video.ini",
    values: { "VIDEO.WIDTH": "1280", "VIDEO.HEIGHT": "720", "VIDEO.FPS_CAP_MS": "0" },
    revision: "v",
    writable: true,
  });
  const user = open(<Settings />);
  await user.click(screen.getByText("Video"));
  await user.selectOptions(await screen.findByLabelText("Resolution"), "1600×900");
  await user.selectOptions(screen.getByLabelText("Scaling"), "fit");
  await user.selectOptions(screen.getByLabelText("FPS limit"), "40");
  await user.click(screen.getByText("Back up & save"));
  expect(invoke).toHaveBeenCalledWith("practice", {
    action: {
      action: "settings",
      group: "video",
      request: {
        operation: "save",
        revision: "v",
        changes: {
          "VIDEO.WIDTH": "1600",
          "VIDEO.HEIGHT": "900",
          "VIDEO.FPS_CAP_MS": "25.000000",
          "CM_LINUX.SCALER": "fit",
        },
      },
    },
  });
});
it("filters CSP controls and stages defaults without saving", async () => {
  vi.mocked(invoke).mockResolvedValue({
    file: "smart_shadows.ini",
    values: { "BASIC.ENABLED": "0", "BASIC.OPACITY2": "0.7" },
    controls: {
      "BASIC.ENABLED": { description: "Active", spec: "0,1", default: "1", hint: "1 or 0" },
      "BASIC.OPACITY2": {
        description: "Opacity",
        spec: "0:1:0",
        default: "1",
        hint: "from 0 to 1",
      },
    },
    revision: "s",
    writable: true,
  });
  const user = open(<Settings csp />);
  await user.type(await screen.findByLabelText("Search this module"), "opacity");
  expect(screen.queryByLabelText("Active")).toBeNull();
  await user.click(screen.getByText("Load module defaults"));
  expect(screen.getByRole("slider")).toHaveValue("1");
  expect(invoke).toHaveBeenCalledOnce();
  await user.click(screen.getByText("Back up & save"));
  expect(invoke).toHaveBeenCalledWith("practice", {
    action: {
      action: "settings",
      group: "smartShadows",
      request: {
        operation: "save",
        revision: "s",
        changes: { "BASIC.ENABLED": "1", "BASIC.OPACITY2": "1" },
      },
    },
  });
});
it("stages a 5700G profile and round trips a custom profile without writing to the game", async () => {
  const storage = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => storage.get(k),
    setItem: (k: string, v: string) => storage.set(k, v),
  });
  try {
    vi.mocked(invoke).mockResolvedValue({
      file: "video.ini",
      values: { "VIDEO.WIDTH": "1280", "VIDEO.HEIGHT": "720", "VIDEO.FPS_CAP_MS": "0" },
      revision: "v",
      writable: true,
    });
    const user = open(<Settings />);
    await user.click(screen.getByText("Video"));
    await user.click(await screen.findByText("Save as custom"));
    await user.click(screen.getByText("Ryzen 5700G"));
    expect(screen.getByLabelText("Resolution")).toHaveValue("1600×900");
    expect(screen.getByLabelText("FPS limit")).toHaveValue("40");
    await user.click(screen.getByText("Load custom"));
    expect(screen.getByLabelText("Resolution")).toHaveValue("1280×720");
    expect(screen.getByLabelText("FPS limit")).toHaveValue("0");
    expect(invoke).toHaveBeenCalledTimes(2);
  } finally {
    vi.unstubAllGlobals();
  }
});
