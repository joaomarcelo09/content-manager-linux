import { invoke } from "@tauri-apps/api/core";

export type Status = {
  appVersion: string;
  steam: "notConfigured" | "selected";
  game: "notConfigured" | "selected";
};

export type StatusFailure = {
  code: "invalidRequest" | "locationsUnavailable" | "unavailable";
};

function failure(error: unknown): StatusFailure {
  if (error && typeof error === "object" && "code" in error) {
    if (error.code === "invalidRequest" || error.code === "locationsUnavailable") {
      return { code: error.code };
    }
  }
  return { code: "unavailable" };
}

export async function getStatus(): Promise<Status> {
  try {
    const result = await invoke<Status>("get_status", { version: 1 });
    if (
      typeof result.appVersion !== "string" ||
      !result.appVersion.trim() ||
      !["notConfigured", "selected"].includes(result.steam) ||
      !["notConfigured", "selected"].includes(result.game)
    ) {
      throw new Error("Invalid status response");
    }
    return result;
  } catch (error) {
    throw failure(error);
  }
}

export type Setup = {
  revision: string;
  epoch: number;
  selected: string | null;
  candidates: string[];
  libraries: string[];
  incomplete: boolean;
  saved: boolean;
  notice: string | null;
  readiness: {
    prefixVersion: string | null;
    guidance: string | null;
    pendingRoot: string | null;
    documents: string | null;
    destination: string | null;
    confirmed: boolean;
  };
};

export type SetupAction =
  | { kind: "discover" | "inspect" | "confirm" }
  | { kind: "select" | "library"; index: number }
  | { kind: "manual"; path: string };

export function updateSetup(revision: string, action: SetupAction) {
  return invoke<void>("update_setup", { version: 1, revision, action });
}

export type Summary = {
  setup?: Setup | null;
  scan: number;
  generation: number;
  phase: "unconfigured" | "scanning" | "cached" | "ready" | "cancelled" | "failed";
  steps: number;
  available: boolean;
  persisted: boolean;
};

export type Target =
  { kind: "car" | "track"; row: number } | { kind: "skin" | "layout"; row: number; child: number };

type Warning = { source: string; problem: string };
type Entry<T> = { name: string; id: T; warnings: Warning[] };
type Skin = Entry<{ car: string; folder: string }>;
type Layout = Entry<{ track: string; kind: "Default" | { Named: string } }>;

type Index = {
  cars: (Entry<string> & { skins: Skin[] })[];
  tracks: (Entry<string> & { layouts: Layout[] })[];
  warnings: Warning[];
};

export type Choice = {
  id: string;
  name: string;
  warnings: Warning[];
  target: Target;
  children?: Choice[];
};

export type Library = { cars: Choice[]; tracks: Choice[]; warnings: Warning[] };
export type Snapshot = Summary & { index?: Library };
export type LibraryChanged = { version: 1 };

export function isLibraryChanged(payload: unknown): payload is LibraryChanged {
  return (
    typeof payload === "object" &&
    payload !== null &&
    !Array.isArray(payload) &&
    "version" in payload &&
    payload.version === 1
  );
}

function choices(index: Index): Library {
  const cars = index.cars.map(({ skins, ...car }, row): Choice => ({
    ...car,
    target: { kind: "car", row },
    children: skins.map(({ id, ...skin }, child) => ({
      ...skin,
      id: id.folder,
      target: { kind: "skin", row, child },
    })),
  }));
  const tracks = index.tracks.map(({ layouts, ...track }, row): Choice => ({
    ...track,
    target: { kind: "track", row },
    children: layouts.map(({ id, ...layout }, child) => ({
      ...layout,
      id: id.kind === "Default" ? "Default" : "Named / " + id.kind.Named,
      target: { kind: "layout", row, child },
    })),
  }));
  return { cars, tracks, warnings: index.warnings };
}

export async function getLibrary(previous?: Snapshot): Promise<Snapshot> {
  const summary = await invoke<Summary>("get_library", { version: 1 });
  if (!summary.available) return summary;
  if (
    previous?.generation === summary.generation &&
    previous.setup?.epoch === summary.setup?.epoch &&
    previous.index
  ) {
    return { ...summary, index: previous.index };
  }
  const index = await invoke<Index>("get_index", { version: 1, generation: summary.generation });
  return { ...summary, index: choices(index) };
}

export function changeScan(scan: number, cancel: boolean) {
  return invoke(cancel ? "cancel_scan" : "refresh_library", { version: 1, scan });
}

export function getPreview(generation: number, item: Target) {
  return invoke<ArrayBuffer>("get_preview", { version: 1, generation, item });
}

type DiagnosticsPreview = { version: 1; revision: number; report: string };

function isDiagnosticEvent(value: unknown) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const event = value as Record<string, unknown>;
  const fields = Object.keys(event).length;
  if (event.category === "unknown") return fields === 1;
  if (typeof event.code !== "string") return false;

  if (event.category === "status") {
    return fields === 2 && ["available", "locationsUnavailable"].includes(event.code);
  }
  if (event.category === "setup") {
    const codes = [
      "unconfigured",
      "selected",
      "confirmed",
      "needsAttention",
      "unavailable",
      "stale",
    ];
    return fields === 2 && codes.includes(event.code);
  }
  if (event.category !== "scan" || fields !== 6 || typeof event.persisted !== "boolean") {
    return false;
  }
  if (!["cached", "ready", "cancelled", "failed"].includes(event.code)) return false;
  return [event.cars, event.tracks, event.warnings].every(
    (count) => typeof count === "number" && Number.isSafeInteger(count) && count >= 0,
  );
}

export async function previewDiagnostics() {
  const preview = await invoke<DiagnosticsPreview>("preview_diagnostics", { version: 1 });
  if (
    preview.version !== 1 ||
    !Number.isInteger(preview.revision) ||
    typeof preview.report !== "string" ||
    preview.report.length > 1024 * 1024
  ) {
    throw new Error("Invalid preview");
  }
  const report = JSON.parse(preview.report);
  if (
    report.version !== 1 ||
    Object.keys(report).length !== 3 ||
    typeof report.truncated !== "boolean" ||
    !Array.isArray(report.events) ||
    !report.events.every(isDiagnosticEvent)
  ) {
    throw new Error("Invalid report");
  }
  return {
    revision: preview.revision,
    report: preview.report,
    count: report.events.length as number,
    truncated: report.truncated as boolean,
  };
}

export function exportDiagnostics(revision: number) {
  return invoke<"saved" | "cancelled">("export_diagnostics", { version: 1, revision });
}
