import "@testing-library/jest-dom/vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import App from "./App";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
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
  vi.mocked(invoke).mockRejectedValueOnce({ code: "locationsUnavailable" }).mockResolvedValueOnce({
    appVersion: "0.1.0",
    game: "notConfigured",
    steam: "notConfigured",
  });
  renderApp();
  expect(screen.getByRole("status")).toHaveTextContent("Checking");
  expect(await screen.findByRole("alert")).toHaveTextContent("XDG");
  expect(invoke).toHaveBeenCalledWith("get_status", { version: 1 });
  await user.tab();
  expect(screen.getByRole("button", { name: "Retry" })).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(await screen.findByText("v0.1.0")).toBeVisible();
  expect(screen.getAllByText("Not configured")).toHaveLength(2);
  expect(screen.getByRole("status")).toHaveTextContent("haven’t been checked");
  expect(screen.getByRole("button", { name: "Refresh" })).toHaveFocus();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("rejects an empty response without showing integration claims", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({});
  renderApp();
  expect(await screen.findByRole("alert")).toHaveTextContent("valid status");
  expect(screen.queryByText("Resolved")).toBeNull();
});
