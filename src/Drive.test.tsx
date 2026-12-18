import "@testing-library/jest-dom/vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { render, screen, cleanup, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, it, expect, vi } from "vitest";
import { Drive } from "./Drive";
import type { Choice } from "./ipc";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});
const entry = (id: string): Choice => ({
  name: id,
  id,
  target: { kind: "car", row: 0 },
  warnings: [],
});
function setup(phase = "idle", conflict?: string) {
  const client = new QueryClient();
  const actions: string[] = [];
  vi.mocked(invoke).mockImplementation(async (_, args) => {
    const { action } = (args as { action: { action: string } }).action;
    if (action === "status") return { phase, key: "trial", active: phase === "running", conflict };
    actions.push(action);
    if (action === "preview") return { token: "checked", target: "/fixture/race.ini" };
    if (action === "start") phase = "running";
    if (action === "restore") phase = "restored";
  });
  const layout = entry("Default");
  const ui = (generation: number) => (
    <QueryClientProvider client={client}>
      <Drive
        generation={generation}
        ready
        confirmed
        car={entry("test")}
        skin={entry("blue")}
        track={{ ...entry("track"), children: [layout] }}
        layout={layout}
      />
    </QueryClientProvider>
  );
  const view = render(ui(1));
  return { actions, user: userEvent.setup(), change: () => view.rerender(ui(2)) };
}
it("requires review and consent, resets on changes and dispatches once", async () => {
  const { user, actions, change } = setup();
  await user.click(await screen.findByText("Review Practice"));
  expect(await screen.findByText("Start Practice")).toBeDisabled();
  await user.click(screen.getByRole("checkbox"));
  change();
  expect(screen.queryByText("Start Practice")).toBeNull();
  await user.click(screen.getByText("Review Practice"));
  await user.click(await screen.findByRole("checkbox"));
  await user.dblClick(screen.getByText("Start Practice"));
  expect(await screen.findByText(/Simulator detected/)).toBeVisible();
  expect(actions).toEqual(["preview", "preview", "start"]);
  expect(screen.queryByText(/Confirm in-game/)).toBeNull();
});
it("leaves an interrupted transaction alone on cancel and supports explicit restore", async () => {
  const { user, actions } = setup("interrupted");
  await user.click(await screen.findByText("Cancel recovery"));
  expect(actions).toEqual([]);
  expect(screen.queryByText("Start Practice")).toBeNull();
  await user.click(screen.getByText("Review recovery"));
  await user.click(screen.getByText("Restore previous settings"));
  await waitFor(() => expect(screen.getByText(/Recovery complete/)).toBeVisible());
  expect(actions).toEqual(["restore"]);
});
it("offers no overwrite for a conflicting file", async () => {
  setup("interrupted", "External edit");
  expect(await screen.findByRole("alert")).toHaveTextContent("External edit");
  expect(screen.queryByText("Restore previous settings")).toBeNull();
  expect(screen.queryByText("Review Practice")).toBeNull();
});
it("requires a new review when skipping CSP for one Practice", async () => {
  const { user } = setup();
  await user.click(await screen.findByText("Review Practice"));
  await user.click(await screen.findByRole("checkbox"));
  await user.selectOptions(screen.getByRole("combobox", { name: /Practice mode/ }), "vanilla");
  expect(screen.queryByText("Start Practice")).toBeNull();
  await user.click(screen.getByText("Review Practice"));
  expect(await screen.findByText(/skipped for this Practice only/)).toBeVisible();
  expect(screen.getByText("Start Practice")).toBeDisabled();
  await user.click(screen.getByRole("checkbox"));
  await user.click(screen.getByText("Start Practice"));
  await screen.findByText(/Simulator detected/);
  expect(
    vi.mocked(invoke).mock.calls.some(([, args]) => {
      const action = (args as { action: unknown }).action as {
        action: string;
        withoutCsp?: boolean;
      };
      return action.action === "start" && action.withoutCsp;
    }),
  ).toBe(true);
});
