import "@testing-library/jest-dom/vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { listen } from "@tauri-apps/api/event";
import App from "./App";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <App />
    </QueryClientProvider>,
  );
}

it("announces path failure and preserves keyboard focus through retry", async () => {
  const user = userEvent.setup();
  vi.mocked(invoke)
    .mockResolvedValueOnce({ phase: "unconfigured" })
    .mockRejectedValueOnce({ code: "locationsUnavailable" })
    .mockResolvedValueOnce({
      appVersion: "0.1.0",
      game: "notConfigured",
      steam: "notConfigured",
    });
  renderApp();
  expect(screen.getByRole("status")).toHaveTextContent("Checking library");
  expect(await screen.findByRole("alert")).toHaveTextContent("XDG");
  expect(invoke).toHaveBeenCalledWith("get_status", { version: 1 });
  await user.tab();
  expect(screen.getByRole("button", { name: "Retry" })).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(await screen.findByText("v0.1.0")).toBeVisible();
  expect(screen.getAllByText("Not configured")).toHaveLength(2);
  expect(screen.getByRole("status")).toHaveTextContent("No installation selected");
  expect(screen.getByRole("button", { name: "Refresh" })).toHaveFocus();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(invoke).toHaveBeenCalledTimes(3);
});

it("rejects an empty response without showing integration claims", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ phase: "unconfigured" }).mockResolvedValueOnce({});
  renderApp();
  expect(await screen.findByRole("alert")).toHaveTextContent("valid status");
  expect(screen.queryByText("Resolved")).toBeNull();
});

function fixture() {
  return {
    cars: Array.from({ length: 1000 }, (_, row) => ({
      id: "car-" + row,
      name: row < 2 ? "Éclair" : "Sprint " + row,
      warnings: row === 1 ? [{ source: "Metadata", problem: "Malformed" }] : [],
      skins: [{ id: { car: "car-" + row, folder: "blue" }, name: "Bleu", warnings: [] }],
    })),
    tracks: ["North", "South"].map((id) => ({
      id,
      name: id,
      warnings: [],
      layouts: [
        { id: { track: id, kind: "Default" }, name: "GP", warnings: [] },
        { id: { track: id, kind: { Named: "short" } }, name: "短い", warnings: [] },
      ],
    })),
    warnings: [] as { source: string; problem: string }[],
  };
}

function desktop() {
  const summary = {
    phase: "ready",
    available: true,
    generation: 1,
    scan: 1,
    steps: 10,
    persisted: true,
  };
  const index = fixture();
  const preview = vi.fn(async (): Promise<ArrayBuffer> => {
    throw "missing";
  });
  let emit: (payload: unknown) => void = () => {};
  vi.mocked(listen).mockImplementation(async (_, handler) => {
    emit = (payload) => handler({ event: "library-changed", id: 0, payload: payload as never });
    return () => {};
  });
  vi.mocked(invoke).mockImplementation(async (command) => {
    switch (command) {
      case "get_library":
        return { ...summary };
      case "get_index":
        return structuredClone(index);
      case "get_preview":
        return preview();
      case "cancel_scan":
        summary.phase = "cancelled";
        summary.available = false;
        summary.generation++;
        return;
      case "refresh_library":
        summary.scan++;
        summary.generation++;
        summary.phase = "ready";
        return;
      default:
        throw new Error(command);
    }
  });
  return {
    summary,
    index,
    preview,
    emit: (payload: unknown) => emit(payload),
    notify: () => emit({ version: 1 }),
  };
}

it("searches all four lists by keyboard and clears incompatible choices", async () => {
  desktop();
  const user = userEvent.setup();
  renderApp();
  const cars = await screen.findByRole("searchbox", { name: "Search cars" });
  expect(within(screen.getByRole("group", { name: "Cars" })).getAllByRole("button")).toHaveLength(
    7,
  );
  await user.tab();
  expect(screen.getByRole("button", { name: "Refresh library" })).toHaveFocus();
  await user.tab();
  expect(cars).toHaveFocus();
  await user.keyboard("écl{ArrowDown}");
  expect(screen.getByRole("button", { name: /car-0/ })).toHaveFocus();
  await user.keyboard("{ArrowDown}");
  const car = screen.getByRole("button", { name: /car-1/ });
  expect(car).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(car).toHaveFocus();
  expect(car).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText(/Malformed/)).toBeVisible();
  await user.tab();
  const previous = screen.getByRole("button", { name: "Previous Cars" });
  expect(previous).toHaveFocus();
  await user.tab();
  const next = screen.getByRole("button", { name: "Next Cars" });
  expect(next).toHaveFocus();
  await user.tab();
  const skins = screen.getByRole("searchbox", { name: "Search skins" });
  expect(skins).toHaveFocus();
  await user.keyboard("bleu{Enter}");
  const skin = screen.getByRole("button", { name: /Bleu/ });
  expect(skin).toHaveFocus();
  expect(skin).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("heading", { name: "Éclair · Bleu" })).toBeVisible();
  await user.tab();
  const tracks = screen.getByRole("searchbox", { name: "Search tracks" });
  expect(tracks).toHaveFocus();
  await user.keyboard("north{Enter}");
  const north = screen.getByRole("button", { name: /North/ });
  expect(north).toHaveFocus();
  await user.tab();
  const layouts = screen.getByRole("searchbox", { name: "Search layouts" });
  expect(layouts).toHaveFocus();
  await user.keyboard("短い{Enter}");
  expect(screen.getByRole("button", { name: /短い/ })).toHaveFocus();
  expect(screen.getByRole("heading", { name: "North · 短い" })).toBeVisible();
  await user.tab({ shift: true });
  expect(layouts).toHaveFocus();
  await user.tab({ shift: true });
  expect(north).toHaveFocus();
  await user.tab({ shift: true });
  expect(tracks).toHaveFocus();
  expect(tracks).toHaveValue("north");
  await user.keyboard("{Control>}a{/Control}south{Enter}");
  const south = screen.getByRole("button", { name: /South/ });
  expect(south).toHaveFocus();
  expect(south).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("heading", { name: "South" })).toBeVisible();
  expect(screen.getByRole("button", { name: /短い/ })).toHaveAttribute("aria-pressed", "false");
  await user.tab({ shift: true });
  expect(tracks).toHaveFocus();
  await user.tab({ shift: true });
  expect(skin).toHaveFocus();
  await user.tab({ shift: true });
  expect(skins).toHaveFocus();
  await user.tab({ shift: true });
  expect(next).toHaveFocus();
  await user.tab({ shift: true });
  expect(previous).toHaveFocus();
  await user.tab({ shift: true });
  expect(car).toHaveFocus();
  await user.tab({ shift: true });
  expect(cars).toHaveFocus();
  await user.keyboard("{Control>}a{/Control}sprint 999{Enter}");
  const replacement = screen.getByRole("button", { name: /car-999/ });
  expect(replacement).toHaveFocus();
  expect(replacement).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("heading", { name: "Sprint 999" })).toBeVisible();
  expect(screen.getByRole("button", { name: /Bleu/ })).toHaveAttribute("aria-pressed", "false");
  expect(await screen.findAllByText("No preview")).not.toHaveLength(0);
});

it("refetches the library only for supported scan notifications", async () => {
  const service = desktop();
  service.summary.phase = "scanning";
  service.summary.available = false;
  renderApp();
  await waitFor(() => expect(listen).toHaveBeenCalled());
  vi.mocked(invoke).mockClear();
  act(() => {
    for (const payload of [undefined, null, {}, [], 1, { version: "1" }, { version: 2 }]) {
      service.emit(payload);
    }
  });
  expect(invoke).not.toHaveBeenCalled();
  service.summary.phase = "cancelled";
  act(service.notify);
  expect(invoke).toHaveBeenCalledWith("get_library", { version: 1 });
  expect(await screen.findByText("Scan cancelled.")).toBeVisible();
});

it("invalidates removed selections on completion and ignores a late notification", async () => {
  const service = desktop();
  service.summary.phase = "cached";
  const user = userEvent.setup();
  renderApp();
  await user.click(await screen.findByRole("button", { name: /car-0/ }));
  await user.click(screen.getByRole("button", { name: /Bleu/ }));
  service.index.cars.shift();
  service.summary.phase = "ready";
  service.summary.generation++;
  act(service.notify);
  expect(await screen.findByRole("alert")).toHaveTextContent("car-0 is no longer available");
  expect(screen.getByRole("searchbox", { name: "Search cars" })).toHaveFocus();
  act(service.notify);
  await waitFor(() => expect(screen.queryByRole("searchbox", { name: "Search skins" })).toBeNull());
  expect(screen.queryByText("car-0")).toBeNull();
});

it.each([
  { cars: 3, tracks: 1, warnings: 1, counts: "3 cars · 1 track", summary: "1 library warning" },
  { cars: 1, tracks: 2, warnings: 2, counts: "1 car · 2 tracks", summary: "2 library warnings" },
])("shows $counts and $summary", async ({ cars, tracks, warnings, counts, summary }) => {
  const { index } = desktop();
  index.cars.length = cars;
  index.tracks.length = tracks;
  index.warnings = Array.from({ length: warnings }, () => ({
    source: "Metadata",
    problem: "Malformed",
  }));
  renderApp();
  expect(await screen.findByText(counts)).toBeVisible();
  expect(screen.getByText(summary)).toBeVisible();
});

it("cancels a provisional scan and retries into an empty library", async () => {
  const service = desktop();
  service.summary.phase = "scanning";
  service.summary.available = false;
  const user = userEvent.setup();
  renderApp();
  expect(await screen.findByRole("progressbar")).toBeVisible();
  service.summary.phase = "cached";
  service.summary.available = true;
  service.summary.generation++;
  await waitFor(() => expect(listen).toHaveBeenCalled());
  act(service.notify);
  expect(await screen.findByText(/Cached results/)).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Cancel scan" }));
  expect(await screen.findByText("Scan cancelled.")).toBeVisible();
  expect(screen.queryByRole("searchbox")).toBeNull();
  expect(invoke).toHaveBeenCalledWith("cancel_scan", { version: 1, scan: 1 });
  service.index.cars = [];
  service.index.tracks = [];
  service.summary.available = true;
  await user.keyboard("{Enter}");
  expect(await screen.findByText(/Library empty/)).toBeVisible();
  expect(screen.getByText("0 cars · 0 tracks")).toBeVisible();
  expect(screen.queryByText(/library warning/i)).toBeNull();
  expect(screen.getByText(/No cars available/)).toBeVisible();
});

it("retries busy previews and shows invalid placeholders", async () => {
  const { preview, index } = desktop();
  index.cars.length = 1;
  index.tracks.length = 0;
  preview.mockRejectedValueOnce("busy").mockRejectedValueOnce("invalid");
  renderApp();
  expect(await screen.findByText("Invalid preview")).toBeVisible();
  expect(preview).toHaveBeenCalledTimes(2);
  expect(invoke).toHaveBeenCalledWith("get_preview", {
    version: 1,
    generation: 1,
    item: { kind: "car", row: 0 },
  });
});

it("keeps failed scans actionable", async () => {
  const { summary } = desktop();
  summary.phase = "failed";
  renderApp();
  expect(await screen.findByText(/Scan failed/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Retry scan" })).toBeEnabled();
});

it("discards a late thumbnail after refresh replaces the row", async () => {
  const { index, preview } = desktop();
  index.cars.length = 1;
  index.tracks.length = 0;
  let finish!: (bytes: ArrayBuffer) => void;
  preview.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const createObjectURL = vi.fn(() => "blob:late");
  vi.stubGlobal(
    "URL",
    class extends URL {
      static createObjectURL = createObjectURL;
    },
  );
  const user = userEvent.setup();
  renderApp();
  await screen.findByText("Loading");
  index.cars[0].name = "Replacement";
  index.cars[0].id = "replacement";
  await user.click(screen.getByRole("button", { name: "Refresh library" }));
  expect(await screen.findByText("Replacement")).toBeVisible();
  await act(async () => {
    finish(new ArrayBuffer(1));
  });
  expect(createObjectURL).not.toHaveBeenCalled();
  expect(await screen.findByText("No preview")).toBeVisible();
});

it("moves across pages and announces missing search results", async () => {
  desktop();
  const user = userEvent.setup();
  renderApp();
  const search = await screen.findByRole("searchbox", { name: "Search cars" });
  await user.click(search);
  await user.keyboard("{ArrowDown}{End}");
  expect(screen.getByRole("button", { name: /car-999/ })).toHaveFocus();
  await user.keyboard("{Home}");
  expect(screen.getByRole("button", { name: /car-0/ })).toHaveFocus();
  await user.tab({ shift: true });
  await user.keyboard("absent");
  expect(screen.getByText(/No matches/)).toBeVisible();
});

function focusViewport() {
  const frames = new Map<number, FrameRequestCallback>();
  let id = 0;
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    frames.set(++id, callback);
    return id;
  });
  vi.stubGlobal("cancelAnimationFrame", (frame: number) => frames.delete(frame));
  vi.stubGlobal("innerWidth", 360);
  vi.stubGlobal("innerHeight", 480);
  const scrollBy = vi.fn();
  const scrollIntoView = vi.fn();
  vi.stubGlobal("scrollBy", scrollBy);
  return {
    scrollIntoView,
    place(control: HTMLElement, top: number, height: number) {
      control.style.outlineWidth = "3px";
      control.style.outlineOffset = "3px";
      control.getBoundingClientRect = () => new DOMRect(25, top, 300, height);
      control.scrollIntoView = scrollIntoView;
    },
    layout() {
      const pending = [...frames.values()];
      frames.clear();
      pending.forEach((callback) => callback(0));
      expect(scrollBy).not.toHaveBeenCalled();
    },
    expectCentered(control: HTMLElement) {
      expect(control).toHaveFocus();
      expect(scrollIntoView.mock.contexts[0]).toBe(control);
      expect(scrollIntoView).toHaveBeenCalledExactlyOnceWith({
        block: "center",
        inline: "nearest",
        behavior: "instant",
      });
    },
  };
}

it("centers keyboard focus only when the control or its outline is clipped", async () => {
  desktop();
  const viewport = focusViewport();
  const user = userEvent.setup();
  renderApp();
  const search = await screen.findByRole("searchbox", { name: "Search cars" });
  const refresh = screen.getByRole("button", { name: "Refresh library" });
  viewport.place(refresh, 6, 60);
  await user.tab();
  expect(refresh).toHaveFocus();
  viewport.layout();
  expect(viewport.scrollIntoView).not.toHaveBeenCalled();

  await user.tab();
  expect(search).toHaveFocus();
  viewport.place(search, 447, 46);
  viewport.layout();
  viewport.expectCentered(search);

  viewport.scrollIntoView.mockClear();
  viewport.place(refresh, 2, 80);
  await user.tab({ shift: true });
  expect(refresh).toHaveFocus();
  viewport.layout();
  viewport.expectCentered(refresh);
});

it("ignores pointer focus and cancels pending keyboard movement", async () => {
  desktop();
  const viewport = focusViewport();
  const user = userEvent.setup();
  renderApp();
  const cars = await screen.findByRole("searchbox", { name: "Search cars" });
  const tracks = screen.getByRole("searchbox", { name: "Search tracks" });
  await user.tab();
  await user.tab();
  expect(cars).toHaveFocus();
  viewport.place(cars, 450, 70);
  viewport.place(tracks, 460, 70);
  await user.click(tracks);
  expect(tracks).toHaveFocus();
  viewport.layout();
  expect(viewport.scrollIntoView).not.toHaveBeenCalled();

  await user.keyboard("{ArrowDown}");
  const north = screen.getByRole("button", { name: /North/ });
  expect(north).toHaveFocus();
  viewport.place(north, 450, 90);
  await user.keyboard("{ArrowDown}");
  const south = screen.getByRole("button", { name: /South/ });
  expect(south).toHaveFocus();
  viewport.place(south, 180, 90);
  viewport.layout();
  expect(viewport.scrollIntoView).not.toHaveBeenCalled();
});

it("reveals enlarged results in a scrolling ancestor before the viewport", async () => {
  desktop();
  const viewport = focusViewport();
  const user = userEvent.setup();
  renderApp();
  const cars = await screen.findByRole("searchbox", { name: "Search cars" });
  await user.click(cars);
  await user.keyboard("écl{Enter}");
  const result = screen.getByRole("button", { name: /car-0/ });
  expect(result).toHaveFocus();
  const group = screen.getByRole("group", { name: "Cars" });
  group.style.overflowY = "auto";
  group.getBoundingClientRect = () => new DOMRect(10, 240, 340, 230);
  Object.defineProperties(group, {
    clientHeight: { value: 230 },
    scrollHeight: { value: 700 },
  });
  viewport.place(result, 370, 140);
  const scroll = vi.fn(() => viewport.place(result, 324, 140));
  group.scrollBy = scroll;
  viewport.layout();
  expect(scroll).toHaveBeenCalledExactlyOnceWith({ left: 0, top: 46, behavior: "instant" });
  expect(viewport.scrollIntoView).not.toHaveBeenCalled();
});

it("reveals restored keyboard focus when a refresh removes the focused skin", async () => {
  const service = desktop();
  service.summary.phase = "cached";
  const viewport = focusViewport();
  const user = userEvent.setup();
  renderApp();
  const cars = await screen.findByRole("searchbox", { name: "Search cars" });
  await user.tab();
  await user.tab();
  expect(cars).toHaveFocus();
  await user.keyboard("{Enter}{Tab}{Tab}{Tab}{Enter}");
  expect(screen.getByRole("button", { name: /Bleu/ })).toHaveFocus();
  viewport.layout();

  viewport.place(cars, -30, 80);
  service.index.cars.shift();
  service.summary.phase = "ready";
  service.summary.generation++;
  act(service.notify);
  expect(await screen.findByRole("alert")).toHaveTextContent("car-0 is no longer available");
  expect(cars).toHaveFocus();
  viewport.layout();
  viewport.expectCentered(cars);
});

it.each([
  ["missing", "No preview"],
  ["invalid", "Invalid preview"],
])("shows loading and %s labels in the result and selection", async (reason, label) => {
  const { index, preview } = desktop();
  index.cars.length = 1;
  index.cars[0].skins = [];
  index.tracks = [];
  let finish!: (error: string) => void;
  const pending = new Promise<ArrayBuffer>((_, reject) => {
    finish = reject;
  });
  preview.mockReturnValue(pending);
  const user = userEvent.setup();
  renderApp();
  await screen.findByRole("searchbox", { name: "Search cars" });
  await user.tab();
  await user.tab();
  await user.keyboard("{Enter}");
  const result = screen.getByRole("button", { name: /car-0/ });
  expect(result).toHaveAccessibleName(/Loading/);
  expect(screen.getAllByText("Loading")).toHaveLength(2);

  await act(async () => finish(reason));
  expect(result).toHaveAccessibleName(new RegExp(label));
  const labels = await screen.findAllByText(label);
  expect(labels).toHaveLength(2);
  for (const message of labels) expect(message).toBeVisible();
});

it("keeps the selected row visible when the selection above it grows after Enter", async () => {
  desktop();
  const viewport = focusViewport();
  const observed = new Set<Element>();
  let resize!: () => void;
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        resize = callback;
      }
      observe(element: Element) {
        observed.add(element);
      }
      disconnect() {
        observed.clear();
      }
    },
  );
  const user = userEvent.setup();
  renderApp();
  await screen.findByRole("searchbox", { name: "Search cars" });
  await user.tab();
  await user.tab();
  await user.keyboard("{ArrowDown}");
  const result = screen.getByRole("button", { name: /car-0/ });
  expect(result).toHaveFocus();
  viewport.place(result, 350, 100);
  viewport.layout();
  await user.keyboard("{Enter}");
  expect(result).toHaveAttribute("aria-pressed", "true");
  viewport.layout();
  expect(viewport.scrollIntoView).not.toHaveBeenCalled();

  const heading = screen.getByRole("heading", { name: "Éclair" });
  expect(observed).toContain(heading.closest(".selection"));
  viewport.place(result, 384, 100);
  resize();
  viewport.layout();
  expect(result).toHaveFocus();
  viewport.expectCentered(result);
});

function onboarding() {
  return {
    revision: "first",
    epoch: 0,
    selected: null,
    candidates: [] as string[],
    libraries: [] as string[],
    saved: false,
    incomplete: false,
    notice: null,
    readiness: {
      prefixVersion: null,
      guidance: null,
      documents: null,
      destination: null,
      pendingRoot: null,
      confirmed: false,
    },
  };
}

it("submits manual validation only on Enter and reports invalid installations", async () => {
  const setup = onboarding();
  let notice = "";
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "get_status") {
      return { appVersion: "1", steam: "notConfigured", game: "notConfigured" };
    }
    if (command === "update_setup") {
      notice = "Invalid installation";
      return;
    }
    return { phase: "unconfigured", setup: { ...setup, notice } };
  });
  const user = userEvent.setup();
  renderApp();
  await screen.findByText("No verified installations found.");
  await user.tab();
  expect(screen.getByRole("button", { name: "Discover again" })).toHaveFocus();
  await user.tab();
  await user.tab();
  expect(screen.getByRole("textbox")).toHaveFocus();
  await user.keyboard("/fixture/missing");
  expect(invoke).not.toHaveBeenCalledWith("update_setup", expect.anything());
  await user.keyboard("{Enter}");
  expect(await screen.findByText("Invalid installation")).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("update_setup", {
    version: 1,
    revision: "first",
    action: { kind: "manual", path: "/fixture/missing" },
  });
});

it("requires separate keyboard actions to inspect and confirm the resolved destination", async () => {
  const base = onboarding();
  const destination = "/external/Assetto Corsa";
  let step = 0;
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "update_setup") {
      step++;
      return;
    }
    return {
      phase: "ready",
      setup: {
        ...base,
        revision: String(step),
        selected: "/game",
        saved: true,
        readiness: {
          ...base.readiness,
          pendingRoot: step ? null : "/external",
          documents: step ? "/external" : null,
          destination: step ? destination : null,
          confirmed: step === 2,
        },
      },
    };
  });
  const user = userEvent.setup();
  renderApp();
  const inspect = await screen.findByRole("button", { name: "Allow inspection" });
  expect(screen.queryByText(destination)).toBeNull();
  inspect.focus();
  await user.keyboard("{Enter}");
  expect(await screen.findByText(destination)).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("update_setup", {
    version: 1,
    revision: "0",
    action: { kind: "inspect" },
  });
  const confirm = screen.getByRole("button", { name: "Confirm destination" });
  confirm.focus();
  await user.keyboard(" ");
  expect(await screen.findByText(/Destination confirmed/)).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("update_setup", {
    version: 1,
    revision: "1",
    action: { kind: "confirm" },
  });
});

it("drops selections and a late index response on a switch with identical item IDs", async () => {
  const user = userEvent.setup();
  const service = desktop();
  const base = onboarding();
  let epoch = 1;
  let generation = 1;
  let release!: (value: unknown) => void;
  const delayed = new Promise((resolve) => {
    release = resolve;
  });
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "get_library") {
      return {
        ...service.summary,
        generation,
        phase: epoch === 1 ? "scanning" : "ready",
        setup: {
          ...base,
          candidates: ["/one", "/two"],
          selected: epoch === 1 ? "/one" : "/two",
          epoch,
          saved: true,
        },
      };
    }
    if (command === "get_index") {
      if (generation === 2) return delayed;
      const index = fixture();
      index.cars[0].name = epoch === 1 ? "Original" : "Replacement";
      return index;
    }
    if (command === "update_setup") {
      epoch = 2;
      generation = 3;
      return;
    }
    throw "missing";
  });
  renderApp();
  await user.click(await screen.findByRole("button", { name: /car-0/ }));
  await user.click(screen.getByText("Switch installation"));
  generation = 2;
  act(() => service.notify());
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("get_index", { version: 1, generation }));
  await user.click(screen.getByRole("button", { name: "Select /two" }));
  expect(await screen.findByText("Replacement")).toBeVisible();
  expect(screen.getByRole("button", { name: /car-0/ })).toHaveAttribute("aria-pressed", "false");
  await act(async () => {
    release(fixture());
    await delayed;
  });
  expect(screen.getByText("Replacement")).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("update_setup", {
    version: 1,
    revision: "first",
    action: { kind: "select", index: 1 },
  });
});

it("previews offline and exports only the reviewed revision by keyboard", async () => {
  const user = userEvent.setup();
  const report = '{"version":1,"truncated":true,"events":[\n{"category":"unknown"}\n]}';
  vi.mocked(invoke)
    .mockRejectedValueOnce("unavailable")
    .mockResolvedValueOnce({ version: 1, revision: 7, report })
    .mockResolvedValueOnce("cancelled")
    .mockRejectedValueOnce({ nested: { path: "/home/USER_SENTINEL" } })
    .mockResolvedValueOnce("saved");
  renderApp();
  const panel = within(screen.getByRole("region", { name: "Offline diagnostics" }));
  await screen.findByRole("button", { name: "Retry library" });
  expect(panel.queryByRole("textbox")).toBeNull();
  expect(invoke).toHaveBeenCalledTimes(1);
  await user.tab();
  await user.tab();
  const refresh = panel.getByRole("button", { name: "Preview diagnostics" });
  expect(refresh).toHaveFocus();
  await user.keyboard("{Enter}");
  const preview = await panel.findByRole("textbox", { name: "Diagnostics JSON" });
  expect(invoke).toHaveBeenLastCalledWith("preview_diagnostics", { version: 1 });
  expect(preview).toHaveValue(report);
  expect(preview).toHaveAttribute("readonly");
  expect(panel.getByText(/Older events omitted/)).toBeVisible();
  await user.tab();
  expect(preview).toHaveFocus();
  await user.tab();
  const save = panel.getByRole("button", { name: /Export preview/ });
  expect(save).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(await panel.findByText("Export cancelled.")).toBeVisible();
  expect(invoke).toHaveBeenLastCalledWith("export_diagnostics", { version: 1, revision: 7 });
  expect(save).toHaveFocus();
  await user.keyboard(" ");
  expect(await panel.findByRole("alert")).toHaveTextContent("Export failed");
  expect(document.body).not.toHaveTextContent("USER_SENTINEL");
  expect(preview).toHaveValue(report);
  await user.keyboard("{Enter}");
  expect(await panel.findByText("Diagnostics saved.")).toBeVisible();
  expect(save).toHaveFocus();
  expect(screen.getByRole("button", { name: "Retry library" })).toBeEnabled();
});

it("recovers from preview failures and reports an empty session", async () => {
  const user = userEvent.setup();
  vi.mocked(invoke)
    .mockRejectedValueOnce("unavailable")
    .mockRejectedValueOnce({ error: [{ credential: "CREDENTIAL_SENTINEL" }] })
    .mockResolvedValueOnce({
      version: 1,
      revision: 1,
      report: JSON.stringify({
        version: 1,
        truncated: false,
        events: [{ category: "unknown", details: { path: "PATH_SENTINEL" } }],
      }),
    })
    .mockResolvedValueOnce({
      version: 1,
      revision: 1,
      report: '{"version":1,"truncated":false,"events":[]}',
    });
  renderApp();
  await screen.findByRole("button", { name: "Retry library" });
  const panel = within(screen.getByRole("region", { name: "Offline diagnostics" }));
  const refresh = panel.getByRole("button", { name: "Preview diagnostics" });
  await user.click(refresh);
  expect(await panel.findByRole("alert")).toHaveTextContent("Preview unavailable");
  expect(document.body).not.toHaveTextContent("CREDENTIAL_SENTINEL");
  expect(panel.queryByRole("button", { name: /Export preview/ })).toBeNull();
  await user.keyboard("{Enter}");
  expect(await panel.findByRole("alert")).toHaveTextContent("Preview unavailable");
  expect(panel.queryByRole("textbox")).toBeNull();
  await user.keyboard("{Enter}");
  expect(await panel.findByText("No events recorded this session.")).toBeVisible();
  expect(panel.queryByRole("alert")).toBeNull();
});
