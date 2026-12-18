import "@testing-library/jest-dom/vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, it, expect, vi } from "vitest";
import { ArchiveDrops } from "./ArchiveDrops";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
  vi.restoreAllMocks();
});
const plan = {
  title: "Circuit.zip",
  digest: "reviewed",
  files: 3,
  size: 5000,
  roots: ["content/tracks/circuit"],
};
function drop(names: string[]) {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
  const client = new QueryClient();
  client.setQueryData(["library"], { scan: 9 });
  let send: () => void = () => {
    throw Error("No drop handler");
  };
  vi.mocked(listen).mockImplementation(async (event, fn) => {
    if (event === "mod-drop")
      send = () => {
        fn({ event, id: 1, payload: [names.length, names.map((n, i) => ["drop/" + i, n])] });
      };
    return () => {};
  });
  render(
    <QueryClientProvider client={client}>
      <ArchiveDrops />
    </QueryClientProvider>,
  );
  act(() => send());
  return userEvent.setup();
}
it("previews the exact destination and leaves the game alone on cancel", async () => {
  vi.mocked(invoke).mockResolvedValueOnce(plan);
  const user = drop(["Circuit.zip"]);
  expect(await screen.findByText("content/tracks/circuit")).toBeVisible();
  await user.click(screen.getByText("Cancel"));
  expect(invoke).toHaveBeenCalledExactlyOnceWith("practice", {
    action: { action: "mods", request: { operation: "inspect", name: "drop/0" } },
  });
});
it("confirms only the reviewed archive, refreshes the library and checks the next one", async () => {
  vi.mocked(invoke)
    .mockResolvedValueOnce(plan)
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce(null)
    .mockRejectedValueOnce("Already installed");
  const user = drop(["Circuit.zip", "other.7z"]);
  await user.click(await screen.findByText("Install & enable"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Already installed");
  expect(invoke).toHaveBeenNthCalledWith(2, "practice", {
    action: {
      action: "mods",
      request: { operation: "install", name: "drop/0", digest: "reviewed" },
    },
  });
  expect(invoke).toHaveBeenNthCalledWith(3, "refresh_library", { version: 1, scan: 9 });
  expect(invoke).toHaveBeenCalledTimes(4);
  expect(screen.queryByText("Install & enable")).toBeNull();
});
it("does not approve a scan after dismissal", async () => {
  let done!: (v: unknown) => void;
  vi.mocked(invoke).mockReturnValueOnce(
    new Promise((resolve) => {
      done = resolve;
    }),
  );
  const user = drop(["Circuit.zip"]);
  await user.click(screen.getByText("Cancel"));
  done(plan);
  await waitFor(() => expect(screen.queryByText("Install & enable")).toBeNull());
  expect(invoke).toHaveBeenCalledOnce();
});
