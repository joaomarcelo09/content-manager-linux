import { invoke } from "@tauri-apps/api/core";

export type Status = {
  appVersion: string;
  steam: "notConfigured";
  game: "notConfigured";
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
      result.steam !== "notConfigured" ||
      result.game !== "notConfigured"
    ) {
      throw new Error("Invalid status response");
    }
    return result;
  } catch (error) {
    throw failure(error);
  }
}
