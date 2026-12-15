import { useQuery } from "@tanstack/react-query";
import { getStatus, type Status, type StatusFailure } from "./ipc";

const messages: Record<StatusFailure["code"], string> = {
  invalidRequest: "The desktop app rejected the request. Check that both versions match.",
  locationsUnavailable: "Set an absolute home or XDG directory and restart the app.",
  unavailable: "The desktop service did not return a valid status. Retry or reopen the app.",
};

const integration = { notConfigured: "Not configured" };

function Details({ status }: { status: Status }) {
  return (
    <>
      <dl>
        <div>
          <dt>Desktop app</dt>
          <dd>v{status.appVersion}</dd>
        </div>
        <div>
          <dt>Application paths</dt>
          <dd className="ready">Resolved</dd>
        </div>
        <div>
          <dt>Steam integration</dt>
          <dd>{integration[status.steam]}</dd>
        </div>
        <div>
          <dt>Game integration</dt>
          <dd>{integration[status.game]}</dd>
        </div>
      </dl>
      <p>Steam and game installations haven’t been checked. Game files remain untouched.</p>
    </>
  );
}

function StatusPanel() {
  const { isFetching, error, data, refetch } = useQuery<Status, StatusFailure>({
    queryKey: ["status"],
    queryFn: getStatus,
    retry: false,
    networkMode: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });

  let label = "Refresh";
  if (error) label = "Retry";
  if (isFetching) label = "Checking…";

  return (
    <section aria-labelledby="status">
      <div className="toolbar">
        <h2 id="status">Local status</h2>
        <button aria-disabled={isFetching} onClick={() => !isFetching && void refetch()}>
          <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M20 10a8 8 0 1 0-1 7M20 4v6h-6"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
            />
          </svg>
          {label}
        </button>
      </div>
      <div role="status" aria-atomic="true">
        {isFetching && <p>Checking local application paths…</p>}
        {!isFetching && !error && data && <Details status={data} />}
      </div>
      {!isFetching && error && (
        <div role="alert">
          <strong>Local status unavailable</strong>
          <p>{messages[error.code]}</p>
        </div>
      )}
    </section>
  );
}

export default function App() {
  return (
    <>
      <header>
        <div className="wrap">
          <span className="brand">Content Manager Linux</span>
          <span className="mode">Offline mode</span>
        </div>
      </header>
      <main className="wrap">
        <div className="hero">
          <span>Steam App ID 244210</span>
          <h1>Assetto Corsa</h1>
          <p>Independent content manager for Linux</p>
        </div>
        <StatusPanel />
      </main>
    </>
  );
}
