import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { mod, PackageDetails, type Plan } from "./Garage";
import { changeScan, type Snapshot } from "./ipc";

type Item = [handle: string, filename: string];
type Batch = [count: number, items: Item[]];
function problem(error: unknown) {
  return typeof error === "string"
    ? error
    : "Could not read this package. Check the archive and try again.";
}

export function ArchiveDrops() {
  const [hover, setHover] = useState(false);
  const [queue, setQueue] = useState<Item[]>([]);
  const [note, setNote] = useState("");
  const dialog = useRef<HTMLDialogElement>(null);
  const client = useQueryClient();
  useEffect(() => {
    let live = true;
    const events = [
      listen<boolean>("mod-hover", ({ payload }) => {
        if (live) setHover(payload);
      }),
      listen<Batch>("mod-drop", ({ payload: [count, items] }) => {
        if (!live) return;
        setHover(false);
        setNote(
          count > 16
            ? "Drop up to 16 archives at a time."
            : count > items.length
              ? "Only local ZIP and 7z archives are supported."
              : "",
        );
        setQueue((q) => [...q, ...items]);
      }),
    ];
    return () => {
      live = false;
      for (const event of events) void event.then((stop) => stop());
    };
  }, []);
  const open = !!(queue.length || note);
  useEffect(() => {
    if (open) dialog.current?.showModal();
    else dialog.current?.close();
  }, [open]);
  const [saving, setSaving] = useState(false);
  const current = queue[0];
  function advance() {
    setQueue((q) => q.slice(1));
  }
  function dismiss() {
    if (!saving) {
      setQueue([]);
      setNote("");
    }
  }
  async function installed(title: string) {
    setNote(title + " installed and enabled.");
    try {
      await client.invalidateQueries({ queryKey: ["addons"] });
      const state = client.getQueryData<Snapshot>(["library"]);
      if (state) {
        await changeScan(state.scan, false);
        await client.invalidateQueries({ queryKey: ["library"] });
      }
    } catch {
      setNote(title + " installed. Refresh the library to see it.");
    }
    advance();
  }
  return (
    <>
      {hover && (
        <div className="dropTarget" role="status">
          <strong>Drop ZIP or 7z to scan</strong>
          <span>Review before installing</span>
        </div>
      )}
      <dialog
        ref={dialog}
        className="garage dropReview"
        aria-labelledby="dropTitle"
        onCancel={(e) => {
          e.preventDefault();
          dismiss();
        }}
      >
        <div className="toolbar">
          <h2 id="dropTitle">{current ? "Review mod" : "Mod packages"}</h2>
          {queue.length > 1 && <span className="eyebrow">{queue.length} remaining</span>}
        </div>
        {note && <p role="status">{note}</p>}
        {current ? (
          <Review
            key={current[0]}
            item={current}
            saving={saving}
            setSaving={setSaving}
            installed={installed}
            skip={advance}
            multiple={queue.length > 1}
            dismiss={dismiss}
          />
        ) : (
          <button onClick={dismiss}>Done</button>
        )}
      </dialog>
    </>
  );
}

function Review({
  item: [name, filename],
  saving,
  setSaving,
  installed,
  skip,
  multiple,
  dismiss,
}: {
  item: Item;
  saving: boolean;
  setSaving: (busy: boolean) => void;
  installed: (title: string) => Promise<void>;
  skip: () => void;
  multiple: boolean;
  dismiss: () => void;
}) {
  const [error, setError] = useState("");
  const lock = useRef(false);
  const query = useQuery({
    queryKey: ["droppedArchive", name],
    queryFn: () => mod<Plan>("inspect", { name }),
    networkMode: "always",
    retry: false,
    staleTime: Infinity,
    gcTime: 0,
  });
  const plan = query.data;
  async function install() {
    if (!plan || lock.current) return;
    lock.current = true;
    setSaving(true);
    setError("");
    try {
      await mod("install", { name, digest: plan.digest });
      await installed(plan.title);
    } catch (e) {
      setError(problem(e));
    } finally {
      setSaving(false);
      lock.current = false;
    }
  }
  return (
    <>
      {query.isPending && (
        <p role="status">
          Scanning <bdi>{filename}</bdi>…
        </p>
      )}
      {query.error && (
        <p role="alert">
          <bdi>{filename}</bdi> · {problem(query.error)}
        </p>
      )}
      {plan && <PackageDetails plan={plan} />}
      {error && <p role="alert">{error}</p>}
      <div className="driveActions">
        <button className="secondary" disabled={saving} onClick={dismiss}>
          {multiple ? "Cancel all" : "Cancel"}
        </button>
        {multiple && (
          <button className="secondary" disabled={saving || query.isPending} onClick={skip}>
            Skip
          </button>
        )}
        {plan && (
          <button disabled={saving} onClick={() => void install()}>
            {saving ? "Installing…" : "Install & enable"}
          </button>
        )}
      </div>
    </>
  );
}
