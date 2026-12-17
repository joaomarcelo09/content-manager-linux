import { useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { type Choice } from "./ipc";
import { Thumbnail } from "./Thumbnail";

const size = 5;

function normalize(value: string) {
  return value.normalize("NFKC").toLowerCase();
}

function Warnings({ item }: { item: Choice }) {
  if (!item.warnings.length) return null;
  return (
    <span className="warning">
      {item.warnings.map(({ source, problem }) => source + " · " + problem).join(", ")}
    </span>
  );
}

type Props = {
  label: string;
  items: Choice[];
  selected?: Choice;
  select: (item: Choice) => void;
  generation: number;
};

function Picker({ label, items, selected, select, generation }: Props) {
  const [search, setSearch] = useState("");
  const [position, setPosition] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const move = useRef(false);
  const query = normalize(search.trim());
  const matches = query
    ? items.filter(
        (item) => normalize(item.name).includes(query) || normalize(item.id).includes(query),
      )
    : items;
  const last = Math.max(0, matches.length - 1);
  const cursor = Math.min(position, last);
  const start = cursor - (cursor % size);
  const end = Math.min(start + size, matches.length);
  const empty = items.length
    ? "No matches. Try another name."
    : "No " + label.toLowerCase() + " available.";

  function focusResult() {
    const result = list.current?.querySelector<HTMLButtonElement>('[tabindex="0"]');
    result?.focus({ preventScroll: true });
  }

  useLayoutEffect(() => {
    if (move.current) {
      focusResult();
      move.current = false;
    }
  });

  function navigate(event: KeyboardEvent, index?: number) {
    let next = index ?? cursor;
    switch (event.key) {
      case "ArrowDown":
        if (index !== undefined) next++;
        break;
      case "ArrowUp":
        next--;
        break;
      case "Home":
        if (index === undefined) return;
        next = 0;
        break;
      case "End":
        if (index === undefined) return;
        next = last;
        break;
      case "Enter":
        if (index !== undefined || !matches[cursor]) return;
        select(matches[cursor]);
        break;
      default:
        return;
    }
    event.preventDefault();
    next = Math.max(0, Math.min(next, last));
    if (next === cursor) {
      focusResult();
    } else {
      move.current = true;
      setPosition(next);
    }
  }

  return (
    <div className="picker" role="group" aria-label={label}>
      <label>
        <span className="toolbar">
          {label}
          <span className="count" aria-hidden="true">
            {matches.length.toLocaleString()}
          </span>
        </span>
        <input
          type="search"
          aria-label={"Search " + label.toLowerCase()}
          placeholder={"Search " + label.toLowerCase()}
          value={search}
          onKeyDown={(event) => navigate(event)}
          onChange={(event) => {
            setSearch(event.target.value);
            setPosition(0);
          }}
        />
      </label>
      <div className="results" ref={list}>
        {matches.slice(start, end).map((item, offset) => (
          <button
            key={item.id}
            type="button"
            aria-pressed={selected?.id === item.id}
            tabIndex={cursor === start + offset ? 0 : -1}
            onFocus={() => setPosition(start + offset)}
            onKeyDown={(event) => navigate(event, start + offset)}
            onClick={() => select(item)}
          >
            <Thumbnail generation={generation} item={item.target} />
            <span>
              <bdi>{item.name}</bdi>
              <small>
                <bdi>{item.id}</bdi>
              </small>
              <Warnings item={item} />
            </span>
          </button>
        ))}
      </div>
      <div className="toolbar pager">
        {items.length > size && (
          <button
            aria-label={"Previous " + label}
            aria-disabled={!start}
            onClick={() => start && setPosition(start - size)}
          >
            ‹
          </button>
        )}
        <span role="status">
          {matches.length > 0 && `${start + 1}–${end} of ${matches.length}`}
          {!matches.length && empty}
        </span>
        {items.length > size && (
          <button
            aria-label={"Next " + label}
            aria-disabled={end >= matches.length}
            onClick={() => end < matches.length && setPosition(end)}
          >
            ›
          </button>
        )}
      </div>
    </div>
  );
}

type PairProps = {
  onChoice: (pair: [Choice | undefined, Choice | undefined]) => void;
  items: Choice[];
  generation: number;
  label: string;
  dependent: string;
  number: string;
};

export function Pair({ items, generation, label, dependent, number, onChoice }: PairProps) {
  const [ids, setIds] = useState<{ parent?: string; child?: string }>({});
  const [removed, setRemoved] = useState("");
  const parent = items.find((item) => item.id === ids.parent);
  const child = parent?.children?.find((item) => item.id === ids.child);
  useLayoutEffect(() => onChoice([parent, child]), [parent, child, onChoice]);
  const root = useRef<HTMLElement>(null);
  const hadFocus = useRef(false);

  if (ids.parent && !parent) {
    setRemoved(ids.parent + " is no longer available. Choose again.");
    setIds({});
  } else if (ids.child && !child) {
    setRemoved(ids.child + " is no longer available. Choose again.");
    setIds({ parent: ids.parent });
  }

  useLayoutEffect(() => {
    if (hadFocus.current && document.activeElement === document.body) {
      root.current?.querySelector("input")?.focus({ preventScroll: true });
    }
  }, [generation]);

  return (
    <section
      ref={root}
      aria-label={label + " and " + dependent}
      onFocus={() => {
        hadFocus.current = true;
      }}
      onBlur={(event) => {
        if (event.relatedTarget) hadFocus.current = false;
      }}
    >
      <div className="selection">
        {parent && <Thumbnail generation={generation} item={(child ?? parent).target} />}
        <div>
          <span className="eyebrow">
            {number} / {label} + {dependent}
          </span>
          <h2 aria-live="polite">
            {parent?.name ?? "Choose a " + label.slice(0, -1).toLowerCase()}
            {child && " · " + child.name}
          </h2>
          {parent && (
            <small>
              {parent.id}
              {child && " / " + child.id}
            </small>
          )}
        </div>
      </div>
      {removed && <p role="alert">{removed}</p>}
      <div className="pair">
        <Picker
          label={label}
          items={items}
          selected={parent}
          generation={generation}
          select={(item) => {
            if (item.id !== ids.parent) setIds({ parent: item.id });
            setRemoved("");
          }}
        />
        {parent ? (
          <Picker
            key={parent.id}
            label={dependent}
            items={parent.children ?? []}
            selected={child}
            generation={generation}
            select={(item) => {
              setIds({ parent: parent.id, child: item.id });
              setRemoved("");
            }}
          />
        ) : (
          <div className="locked">
            <strong>{dependent}</strong>
            <p>
              Select a {label.slice(0, -1).toLowerCase()} to see compatible{" "}
              {dependent.toLowerCase()}.
            </p>
          </div>
        )}
      </div>
    </section>
  );
}
