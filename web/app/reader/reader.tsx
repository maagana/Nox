"use client";

import { useEffect, useRef } from "react";
import { cycleAt, cycleOn, type Cycle, type Highlight, INKS, press } from "./ink";
import { Places } from "./place";
import { Turner } from "./turn";
import "./reader.css";

/** How long the mouse lies still before the pointer leaves the page. */
const STILL = 3000;
/** How long after its last movement a trackpad has let go. */
const QUIET = 120;

// Only for this trial. A real book will carry its own marks, as a .nox file does.
const savedAs = (id: string) => `reader-trial:${id}`;

/** Turns whatever is inside it into pages. The words arrive already built, so this only
 *  moves them, and React never draws the book again. */
export default function Reader({ id, children }: { id: string; children: React.ReactNode }) {
  const windowRef = useRef<HTMLElement>(null);
  const flowRef = useRef<HTMLDivElement>(null);

  useEffect(() => openBook(id, windowRef.current!, flowRef.current!), [id]);

  return (
    // Clipped rather than hidden, because a browser can still scroll something hidden.
    <main ref={windowRef} className="book fixed inset-0 touch-none overflow-clip">
      <div
        ref={flowRef}
        className="flow opacity-0 transition-opacity duration-300 will-change-transform"
      >
        {children}
      </div>
    </main>
  );
}

function openBook(id: string, page: HTMLElement, flow: HTMLElement): () => void {
  const places = new Places(flow);
  const saved = recall(id);
  let place = saved.place;
  let highlights = saved.highlights;
  let step = 0;
  let last = 0;
  let cycle: Cycle | undefined;

  const save = () => localStorage.setItem(savedAs(id), JSON.stringify({ place, highlights }));

  const turner = new Turner(
    () => last,
    (at) => {
      flow.style.transform = `translate3d(${-at * step}px, 0, 0)`;
    },
    (at) => {
      place = places.firstOn(at);
      save();
    },
  );

  /** The browser paints these itself, under the letters. The book's HTML never changes. */
  function paint() {
    if (!("highlights" in CSS)) return;
    for (const ink of INKS) {
      const same = highlights.filter((one) => one.ink === ink);
      CSS.highlights.set(ink, new Highlight(...same.map(({ from, to }) => places.range(from, to))));
    }
  }

  /** Puts the same words back on the screen, whatever shape the page is now. */
  function fit() {
    step = places.step();
    last = places.lastPage();
    turner.jump(places.pageOf(place));
  }
  const size = new ResizeObserver(fit);
  size.observe(flow);

  fit();
  paint();
  flow.style.opacity = "1";

  function pressH() {
    const chosen = getSelection();
    if (chosen && !chosen.isCollapsed) {
      const { startContainer, startOffset, endContainer, endOffset } = chosen.getRangeAt(0);
      const from = places.placeOf(startContainer, startOffset);
      const to = places.placeOf(endContainer, endOffset);
      if (from === undefined || to === undefined) return;
      cycle = cycleOn(from, to, places.words, highlights);
      // The gray of the selection would hide the ink under it.
      chosen.removeAllRanges();
    }
    if (!cycle) return;
    highlights = press(cycle, places.words);
    paint();
    save();
  }

  const listen = new AbortController();
  const { signal } = listen;

  addEventListener(
    "keydown",
    (event) => {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      const way = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
      if (way) {
        event.preventDefault();
        if (event.repeat) turner.hold(way);
        else turner.turn(way);
      } else if (event.key.toLowerCase() === "h" && !event.repeat) pressH();
    },
    { signal },
  );
  addEventListener("keyup", (event) => event.key.startsWith("Arrow") && turner.release(), { signal });
  addEventListener("blur", () => turner.release(), { signal });

  let quiet = 0;
  addEventListener(
    "wheel",
    (event) => {
      if (event.ctrlKey) return;
      event.preventDefault();
      turner.release();
      const by = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
      if (!quiet && isNotch(event)) return turner.turn(Math.sign(by));
      turner.drag(by / step);
      clearTimeout(quiet);
      quiet = window.setTimeout(() => {
        quiet = 0;
        turner.drop();
      }, QUIET);
    },
    { signal, passive: false },
  );

  let finger: number | undefined;
  page.addEventListener("touchstart", (event) => (finger = event.touches[0].clientX), { signal });
  page.addEventListener(
    "touchmove",
    (event) => {
      // While words are being selected, the finger is moving the selection and not the page.
      if (finger === undefined || !getSelection()?.isCollapsed) return;
      const now = event.touches[0].clientX;
      turner.drag((finger - now) / step);
      finger = now;
    },
    { signal },
  );
  for (const end of ["touchend", "touchcancel"] as const) {
    page.addEventListener(end, () => turner.drop(), { signal });
  }

  // A click chooses the highlight under it, for H to change.
  page.addEventListener(
    "click",
    () => {
      const chosen = getSelection();
      const at = chosen?.isCollapsed ? places.placeOf(chosen.anchorNode, chosen.anchorOffset) : undefined;
      cycle = at === undefined ? undefined : cycleAt(at, places.words, highlights);
    },
    { signal },
  );

  let still = 0;
  const stir = () => {
    page.style.cursor = "";
    clearTimeout(still);
    still = window.setTimeout(() => (page.style.cursor = "none"), STILL);
  };
  addEventListener("mousemove", stir, { signal });
  stir();

  return () => {
    listen.abort();
    size.disconnect();
    turner.stop();
    clearTimeout(quiet);
    clearTimeout(still);
    if ("highlights" in CSS) CSS.highlights.clear();
  };
}

/** A mouse wheel moves in whole notches of 120. A trackpad sends a stream of small steps. */
function isNotch(event: WheelEvent): boolean {
  const { wheelDeltaX = 0, wheelDeltaY = 0 } = event as WheelEvent & {
    wheelDeltaX?: number;
    wheelDeltaY?: number;
  };
  const moved = wheelDeltaY || wheelDeltaX;
  return event.deltaMode !== 0 || (moved !== 0 && moved % 120 === 0);
}

function recall(id: string): { place: number; highlights: Highlight[] } {
  try {
    return { place: 0, highlights: [], ...JSON.parse(localStorage.getItem(savedAs(id)) ?? "{}") };
  } catch {
    return { place: 0, highlights: [] };
  }
}
