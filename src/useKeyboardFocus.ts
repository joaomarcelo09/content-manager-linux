import { useEffect, useRef } from "react";

function adjustment(start: number, end: number, min: number, max: number) {
  if (start <= min && end >= max) return 0;
  if (start < min) return Math.floor(start - min);
  if (end > max) return Math.ceil(end - max);
  return 0;
}

function scrollable(overflow: string) {
  return overflow === "auto" || overflow === "scroll" || overflow === "hidden";
}

function reveal(target: HTMLElement) {
  const style = getComputedStyle(target);
  const margin = (parseFloat(style.outlineWidth) || 0) + (parseFloat(style.outlineOffset) || 0);
  const root = document.documentElement;
  for (let parent = target.parentElement; parent; parent = parent.parentElement) {
    const viewport = parent === root;
    const { overflowX, overflowY } = getComputedStyle(parent);
    const horizontal =
      viewport || (scrollable(overflowX) && parent.scrollWidth > parent.clientWidth);
    const vertical =
      viewport || (scrollable(overflowY) && parent.scrollHeight > parent.clientHeight);
    if (!horizontal && !vertical) continue;

    const rect = target.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    const bounds = parent.getBoundingClientRect();
    const x = viewport ? 0 : bounds.left + parent.clientLeft;
    const y = viewport ? 0 : bounds.top + parent.clientTop;
    const width = parent.clientWidth || window.innerWidth;
    const height = parent.clientHeight || window.innerHeight;
    const left = horizontal ? adjustment(rect.left, rect.right, x + margin, x + width - margin) : 0;
    const top = vertical ? adjustment(rect.top, rect.bottom, y + margin, y + height - margin) : 0;
    if (!left && !top) continue;
    if (viewport) {
      target.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
      return;
    }
    parent.scrollBy({ left, top, behavior: "instant" });
  }
}

export function useKeyboardFocus() {
  const main = useRef<HTMLElement>(null);

  useEffect(() => {
    const root = main.current;
    if (!root) return;
    let keyboard = false;
    let frame = 0;
    let observed: Element | null = null;
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(schedule);

    function clear() {
      cancelAnimationFrame(frame);
      observer?.disconnect();
      observed = null;
    }

    function schedule() {
      const target = document.activeElement;
      if (!keyboard || !(target instanceof HTMLElement) || !root?.contains(target)) return;
      if (observed !== target) {
        clear();
        observed = target;
        for (let node: Element | null = target; node; node = node.parentElement) {
          observer?.observe(node);
          if (node === root) break;
          let earlier = node.previousElementSibling;
          while (earlier) {
            observer?.observe(earlier);
            earlier = earlier.previousElementSibling;
          }
        }
      }
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (keyboard && document.activeElement === target && root.contains(target)) reveal(target);
      });
    }

    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Shift" || event.ctrlKey || event.altKey || event.metaKey) return;
      keyboard = true;
      if (event.key !== "Tab") schedule();
    }

    function onPointerDown() {
      keyboard = false;
      clear();
    }

    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("pointerdown", onPointerDown, true);
    root.addEventListener("focusin", schedule);
    root.addEventListener("focusout", clear);
    root.addEventListener("click", schedule);
    window.addEventListener("resize", schedule);
    return () => {
      clear();
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("pointerdown", onPointerDown, true);
      root.removeEventListener("focusin", schedule);
      root.removeEventListener("focusout", clear);
      root.removeEventListener("click", schedule);
      window.removeEventListener("resize", schedule);
    };
  }, []);

  return main;
}
