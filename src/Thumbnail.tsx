import { useEffect, useState } from "react";
import { getPreview, type Target } from "./ipc";

const waiting = new Set<() => void>();
let running = 0;

function pump() {
  while (running < 4 && waiting.size) {
    const next = waiting.values().next().value!;
    waiting.delete(next);
    running++;
    next();
  }
}

function Image({ generation, item }: { generation: number; item: Target }) {
  const [url, setUrl] = useState("");
  const [label, setLabel] = useState("Loading");

  useEffect(() => {
    let live = true;
    let source = "";
    let retries = 0;
    let timer: ReturnType<typeof setTimeout>;

    function enqueue() {
      waiting.add(request);
      pump();
    }

    function request() {
      getPreview(generation, item)
        .then((bytes) => {
          if (!live) return;
          source = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
          setUrl(source);
        })
        .catch((error) => {
          if (!live) return;
          if (error === "busy" && retries < 3) {
            timer = setTimeout(enqueue, 100 * 2 ** retries++);
          } else {
            setLabel(error === "invalid" ? "Invalid preview" : "No preview");
          }
        })
        .finally(() => {
          running--;
          pump();
        });
    }

    enqueue();
    return () => {
      live = false;
      waiting.delete(request);
      clearTimeout(timer);
      if (source) URL.revokeObjectURL(source);
    };
  }, [generation, item]);

  if (!url) return <span className="preview-label">{label}</span>;
  return (
    <img
      src={url}
      alt=""
      onError={() => {
        setUrl("");
        setLabel("Invalid preview");
      }}
    />
  );
}

export function Thumbnail({ generation, item }: { generation: number; item: Target }) {
  return (
    <span className="thumbnail">
      <Image key={JSON.stringify([generation, item])} generation={generation} item={item} />
    </span>
  );
}
