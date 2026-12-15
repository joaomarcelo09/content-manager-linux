import { useState } from "react";
import { exportDiagnostics, previewDiagnostics } from "./ipc";

type Preview = Awaited<ReturnType<typeof previewDiagnostics>>;

export function DiagnosticsPanel() {
  const [preview, setPreview] = useState<Preview>();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");

  async function refresh() {
    if (busy) return;
    setBusy(true);
    setError("");
    setMessage("Preparing preview…");
    try {
      const next = await previewDiagnostics();
      setPreview(next);
      setMessage(next.count ? "Preview ready." : "No events recorded this session.");
    } catch {
      setPreview(undefined);
      setMessage("");
      setError("Preview unavailable. Try again.");
    } finally {
      setBusy(false);
    }
  }

  async function save() {
    if (busy || !preview) return;
    setBusy(true);
    setError("");
    setMessage("Choose a new local file.");
    try {
      const result = await exportDiagnostics(preview.revision);
      if (result === "saved") setMessage("Diagnostics saved.");
      else if (result === "cancelled") setMessage("Export cancelled.");
      else throw new Error("Invalid export result");
    } catch (failure) {
      setMessage("");
      setError(
        failure === "stale"
          ? "Refresh the preview before exporting."
          : "Export failed. Try a new filename in a writable local folder.",
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="diagnostics" aria-labelledby="diagnostics">
      <div className="toolbar">
        <h2 id="diagnostics">Offline diagnostics</h2>
        <button aria-disabled={busy} onClick={refresh}>
          {preview ? "Refresh preview" : "Preview diagnostics"}
        </button>
      </div>
      <p>Review session outcomes and counts before saving. Nothing is uploaded.</p>
      {preview && (
        <>
          {preview.truncated && <p>Older events omitted to fit the report.</p>}
          <textarea aria-label="Diagnostics JSON" readOnly value={preview.report} />
          <button aria-disabled={busy} onClick={save}>
            Export preview…
          </button>
        </>
      )}
      {message && <p role="status">{message}</p>}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
