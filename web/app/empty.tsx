import { useEffect, useReducer, useState } from "react";

// Drawn on one side and mirrored, so it is exactly symmetrical around x = 500.
const RUNE =
  "M500 0C620 150 785 335 955 385C982 393 986 412 977 440C955 510 915 545 854 556C790 470 705 370 630 312C595 285 564 285 564 335C564 580 590 800 646 985C600 1012 550 1022 500 1022C450 1022 400 1012 354 985C410 800 436 580 436 335C436 285 405 285 370 312C295 370 210 470 146 556C85 545 45 510 23 440C14 412 18 393 45 385C215 335 380 150 500 0Z";

// The types a PDF or EPUB may be dragged in under. Some computers don't know EPUB, and say nothing.
const MAYBE = /^$|pdf|epub|zip|octet-stream/;

/** Looks inside the file, because a name can be wrong. */
async function isBook(file: File): Promise<boolean> {
  try {
    const start = await file.slice(0, 1024).text();
    if (start.includes("%PDF-")) return true;
    // An EPUB is a zip that says what it is near the start. Careless ones only say so by name.
    return (
      start.startsWith("PK") &&
      (start.includes("application/epub+zip") || /\.epub$/i.test(file.name))
    );
  } catch {
    // A folder can be dropped too, but not read.
    return false;
  }
}

/** What to tell someone about the files they brought, or nothing if all is well. */
async function problemWith(files: File[]): Promise<string> {
  if (files.length > 1) return "One file at a time.";
  if (files.length === 1 && !(await isBook(files[0]))) return "Nox takes PDF and EPUB files.";
  return "";
}

/** A labyrinth with nothing in it yet: only the rune, waiting for a file. */
export default function Empty() {
  const [over, setOver] = useState(false);
  // Counted, so the same sentence twice in a row starts over instead of fading halfway.
  const [problem, say] = useReducer(
    (last: { text: string; count: number }, text: string) =>
      text || last.text ? { text, count: last.count + 1 } : last,
    { text: "", count: 0 },
  );

  // The whole window catches the file, so nobody has to aim at the rune.
  useEffect(() => {
    const hasFile = (event: DragEvent) => event.dataTransfer?.types.includes("Files");

    function drag(event: DragEvent) {
      if (!hasFile(event)) return;
      // Browsers refuse a drop unless the page says, over and over, that it wants one.
      event.preventDefault();
      event.dataTransfer!.dropEffect = "copy";
      // Clearly something else, like a photo, leaves the rune dim.
      say("");
      setOver([...event.dataTransfer!.items].some((item) => MAYBE.test(item.type)));
    }

    function leave(event: DragEvent) {
      // This also fires between parts of the page. Only leaving the window has nowhere next.
      if (!event.relatedTarget) setOver(false);
    }

    function drop(event: DragEvent) {
      if (!hasFile(event)) return;
      // Without this, the browser would leave Nox and open the file itself.
      event.preventDefault();
      setOver(false);
      // With no problem, the converter will take the file from here, and from the picker below.
      void problemWith([...event.dataTransfer!.files]).then(say);
    }

    window.addEventListener("dragover", drag);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragover", drag);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  }, []);

  return (
    <>
      {/* A label opens the file picker by itself, which is the way in for phones and keyboards. */}
      <label
        className={`cursor-pointer rounded-lg p-6 transition-colors duration-300 has-focus-visible:outline-2 has-focus-visible:outline-foreground ${
          over ? "text-foreground" : "text-foreground/40 hover:text-foreground/60"
        }`}
      >
        <input
          type="file"
          accept=".pdf,.epub"
          aria-label="Add a PDF or EPUB"
          className="sr-only"
          onChange={(event) => {
            void problemWith([...(event.target.files ?? [])]).then(say);
            // Forgets the choice, so the same file can be chosen again.
            event.target.value = "";
          }}
        />
        {/* The box fits the shape exactly, so centering the box centers the rune. */}
        <svg viewBox="19 0 962 1022" fill="currentColor" aria-hidden="true" className="h-8">
          <path d={RUNE} />
        </svg>
      </label>
      {/* Hangs below the rune without taking up room, so the rune never moves. */}
      <p
        role="alert"
        className="pointer-events-none absolute inset-x-6 top-1/2 mt-12 text-center text-[15px] text-foreground/60"
      >
        {problem.text && (
          <span key={problem.count} className="animate-notice">
            {problem.text}
          </span>
        )}
      </p>
    </>
  );
}
