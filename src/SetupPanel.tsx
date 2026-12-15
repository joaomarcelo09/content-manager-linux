import { useState } from "react";
import type { Setup, SetupAction } from "./ipc";

type Props = {
  setup: Setup;
  pending: boolean;
  act: (action: SetupAction) => void;
};

function Path({ value }: { value: string }) {
  return <bdi dir="ltr">{value}</bdi>;
}

export function SetupPanel({ setup, pending, act }: Props) {
  const [path, setPath] = useState("");
  const { selected, candidates, libraries, readiness } = setup;

  return (
    <section className="setup" aria-labelledby="installation">
      <div className="toolbar">
        <h2 id="installation" tabIndex={-1}>
          {selected ? "Current installation" : "Choose an installation"}
        </h2>
        <button aria-disabled={pending} onClick={() => act({ kind: "discover" })}>
          Discover again
        </button>
      </div>
      <div role="status" aria-atomic="true">
        {pending && <p>Checking installation…</p>}
        {setup.notice && <p className="warning">{setup.notice}</p>}
        {selected && (
          <>
            <Path value={selected} />
            {!setup.saved && <p>Selection not saved. Check XDG configuration permissions.</p>}
            <p>
              Read-only browsing · Compatibility tool unknown
              {readiness.prefixVersion && <> · Prefix hint {readiness.prefixVersion}</>}
            </p>
            {readiness.guidance && <p>{readiness.guidance}</p>}
            {readiness.confirmed && (
              <p className="ready">Destination confirmed for this session.</p>
            )}
          </>
        )}
        {!selected && !candidates.length && <p>No verified installations found.</p>}
        {setup.incomplete && <p>Some Steam entries were unreadable or invalid. Check access.</p>}
      </div>
      {readiness.pendingRoot && (
        <div className="destination">
          Inspect this external folder for the selected installation?
          <Path value={readiness.pendingRoot} />
          <button aria-disabled={pending} onClick={() => act({ kind: "inspect" })}>
            Allow inspection
          </button>
        </div>
      )}
      {readiness.destination && readiness.documents && (
        <div className="destination">
          Documents
          <Path value={readiness.documents} />
          Resolved configuration directory
          <Path value={readiness.destination} />
          {!readiness.confirmed && (
            <>
              <p>Confirm this directory for this installation and session. No files will change.</p>
              <button aria-disabled={pending} onClick={() => act({ kind: "confirm" })}>
                Confirm destination
              </button>
            </>
          )}
        </div>
      )}
      <details open={!selected} key={setup.epoch}>
        <summary>{selected ? "Switch installation" : "Installation options"}</summary>
        {candidates.map((folder, index) => (
          <div className="toolbar" key={folder}>
            <Path value={folder} />
            {folder === selected ? (
              <span className="ready">Selected</span>
            ) : (
              <button
                aria-disabled={pending}
                aria-label={`Select ${folder}`}
                onClick={() => act({ kind: "select", index })}
              >
                Select
              </button>
            )}
          </div>
        ))}
        {libraries.length > 0 && (
          <p>Steam lists additional libraries. Review before allowing discovery.</p>
        )}
        {libraries.map((folder, index) => (
          <div className="toolbar" key={folder}>
            <Path value={folder} />
            <button
              aria-disabled={pending}
              aria-label={`Check library ${folder}`}
              onClick={() => act({ kind: "library", index })}
            >
              Check library
            </button>
          </div>
        ))}
        <form
          onSubmit={(event) => {
            event.preventDefault();
            act({ kind: "manual", path });
          }}
        >
          <label>
            Absolute game folder containing acs.exe
            <input
              required
              maxLength={4096}
              value={path}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => setPath(event.target.value)}
            />
          </label>
          <button aria-disabled={pending}>Validate and select</button>
        </form>
      </details>
    </section>
  );
}
