"use client";

import Link from "next/link";
import { useEffect, useRef, useState } from "react";
import { ArrowLabel, softButton, solidButton } from "./arrow-button";
import { forget, keep, recall } from "./keep";
import { type Labyrinth, newWords, openLabyrinth, readWords } from "./key";
import NoxMark from "./nox-mark";
import { Heading, Page } from "./page-parts";
import { create, find } from "./server";

type Question = { place: number; choices: string[] };

type Screen =
  | { at: "opening" }
  | { at: "door" }
  | { at: "words"; words: string[] }
  | { at: "check"; words: string[]; questions: Question[] }
  | { at: "import" }
  | { at: "inside" };

const PLACES = Array.from({ length: 12 }, (_, i) => i);

const size = "h-12 w-full sm:h-11";
// Dim and still until it can be used.
const main = `${solidButton} ${size} disabled:pointer-events-none disabled:bg-foreground/8 disabled:text-foreground/40`;
const second = `${softButton} ${size}`;
// Down the left column, then down the right. The words and the import boxes share it.
const twelve = "grid h-full grid-flow-col grid-cols-2 grid-rows-6";

// Walks someone from the door to an open labyrinth, or straight in if this browser remembers one.
// The children are what stands inside.
export default function Enter({ children }: { children: React.ReactNode }) {
  const [screen, go] = useState<Screen>({ at: "opening" });

  useEffect(() => {
    void recall().then((labyrinth) =>
      go(labyrinth ? { at: "inside" } : { at: "door" }),
    );
  }, []);

  // Ctrl+Q leaves the labyrinth from anywhere in it. This browser forgets it, so only the twelve
  // words lead back in.
  const inside = screen.at === "inside";
  useEffect(() => {
    if (!inside) return;
    async function onKeyDown(event: KeyboardEvent) {
      if (!event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) return;
      if (event.key.toLowerCase() !== "q") return;
      event.preventDefault();
      // Storage can be blocked. Then nothing was kept, and there is nothing to forget.
      await forget().catch(() => {});
      // The open book is noted here, and must not greet whoever enters next.
      history.replaceState(null, "");
      go({ at: "door" });
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [inside]);

  /** Asks the server for the labyrinth these words open and goes in, or says why it cannot. */
  async function open(
    text: string,
    ask: (labyrinth: Labyrinth) => Promise<string>,
  ): Promise<string> {
    const read = await readWords(text);
    if ("problem" in read) return read.problem;
    let labyrinth: Labyrinth;
    try {
      labyrinth = await openLabyrinth(read.words);
    } catch {
      return "This browser cannot make the key. Try a newer one.";
    }
    const problem = await ask(labyrinth);
    if (problem) return problem;
    await keep(labyrinth);
    go({ at: "inside" });
    return "";
  }

  if (screen.at === "inside") return children;

  // Nothing in the flow can be selected, except what someone types.
  return (
    <Page>
      {screen.at === "door" && <Corner />}
      <div className="w-full max-w-sm select-none">{show()}</div>
    </Page>
  );

  function show() {
    switch (screen.at) {
      // Only for a moment, so someone already inside does not see the door first.
      case "opening":
        return null;

      case "door":
        return (
          <div className="flex flex-col gap-8">
            <div className="flex flex-col items-center gap-6">
              <NoxMark className="h-14" />
              <Heading title="Nox" line="Enter your labyrinth" />
            </div>
            <div className="flex flex-col gap-3">
              <button
                type="button"
                className={main}
                onClick={async () => go({ at: "words", words: await newWords() })}
              >
                <ArrowLabel>Create new labyrinth</ArrowLabel>
              </button>
              <button type="button" className={second} onClick={() => go({ at: "import" })}>
                <ArrowLabel>Import existing labyrinth</ArrowLabel>
              </button>
            </div>
          </div>
        );

      case "words": {
        const { words } = screen;
        return (
          <Step
            title="Your twelve words"
            line="Write them down. Anyone with them can enter, and nobody can replace them."
            back={() => go({ at: "door" })}
            action="I wrote them down"
            onAction={() => go({ at: "check", words, questions: threeQuestions(words) })}
          >
            <WordCard words={words} />
          </Step>
        );
      }

      case "check": {
        const { words, questions } = screen;
        return (
          <Check
            words={words}
            questions={questions}
            back={() => go({ at: "words", words })}
            open={(text) => open(text, create)}
          />
        );
      }

      case "import":
        return <Import back={() => go({ at: "door" })} open={(text) => open(text, find)} />;
    }
  }
}

/** The way to the desktop app, in the top right corner. It takes up no room, so nothing moves. */
function Corner() {
  return (
    <nav className="absolute top-2 right-2">
      <Link
        href="/download"
        className="block rounded-lg p-4 text-[15px] text-foreground/60 transition-colors select-none hover:text-foreground focus-visible:outline-2 focus-visible:-outline-offset-4 focus-visible:outline-foreground"
      >
        Download
      </Link>
    </nav>
  );
}

/** Three of the words, each picked out of three choices. */
function Check({
  words,
  questions,
  back,
  open,
}: {
  words: string[];
  questions: Question[];
  back: () => void;
  open: (text: string) => Promise<string>;
}) {
  const [picks, setPicks] = useState<Record<number, string>>({});
  const [problem, setProblem] = useState("");
  const [first, second, third] = questions.map(({ place }) => place + 1);

  return (
    <Step
      title="Check your copy"
      line={`Choose words ${first}, ${second} and ${third}.`}
      back={back}
      action="Enter"
      ready={questions.every(({ place }) => picks[place])}
      problem={problem}
      onAction={async () => {
        const wrong = questions.find(({ place }) => picks[place] !== words[place]);
        setProblem(
          wrong ? `Word ${wrong.place + 1} does not match your words.` : await open(words.join(" ")),
        );
      }}
    >
      <div className="flex h-full flex-col justify-between">
        {questions.map(({ place, choices }) => (
          <fieldset key={place}>
            <legend className="pb-2 text-[15px] text-foreground/60">Word {place + 1}</legend>
            <div className="grid grid-cols-3 gap-2">
              {choices.map((word) => (
                <label
                  key={word}
                  className="flex h-12 cursor-pointer items-center justify-center rounded-lg bg-foreground/8 text-[15px] transition-colors hover:bg-foreground/12 has-checked:bg-foreground/20 has-checked:font-semibold has-checked:inset-ring has-checked:inset-ring-foreground has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-foreground"
                >
                  <input
                    type="radio"
                    name={`word-${place}`}
                    className="sr-only"
                    checked={picks[place] === word}
                    onChange={() => {
                      setPicks({ ...picks, [place]: word });
                      setProblem("");
                    }}
                  />
                  {word}
                </label>
              ))}
            </div>
          </fieldset>
        ))}
      </div>
    </Step>
  );
}

/** Twelve boxes. Pasting all the words into any one of them fills them all. */
function Import({ back, open }: { back: () => void; open: (text: string) => Promise<string> }) {
  const [words, setWords] = useState<string[]>(() => PLACES.map(() => ""));
  const [problem, setProblem] = useState("");
  const boxes = useRef<(HTMLInputElement | null)[]>([]);

  const focus = (place: number) => boxes.current[Math.max(0, Math.min(place, 11))]?.focus();

  /** Puts words in from one box onwards. All twelve always start at the first box. */
  function fill(place: number, found: string[]) {
    if (found.length > 12) {
      return setProblem(`That is ${found.length} words. A labyrinth has 12.`);
    }
    const start = found.length === 12 ? 0 : place;
    setWords(words.map((word, i) => found[i - start] ?? word));
    setProblem("");
    focus(start + found.length);
  }

  return (
    <Step
      title="Enter your twelve words"
      line="Only the ones Nox gave you. Never enter the words of a crypto wallet here."
      back={back}
      action="Enter"
      ready={words.every(Boolean)}
      problem={problem}
      onAction={async () => setProblem(await open(words.join(" ")))}
    >
      <ol className={`${twelve} gap-2`}>
        {PLACES.map((place) => (
          <li key={place}>
            <label className="flex h-full cursor-text items-center gap-2 rounded-lg bg-foreground/8 px-3 focus-within:inset-ring focus-within:inset-ring-foreground">
              <span className="w-5 shrink-0 text-right text-[15px] text-foreground/60 tabular-nums">
                {place + 1}
              </span>
              {/* 16px text, because phones zoom the page in on anything smaller. The words are a
                  secret, so the browser should not remember, correct or spell-check them. */}
              <input
                ref={(box) => {
                  boxes.current[place] = box;
                }}
                type="text"
                aria-label={`Word ${place + 1}`}
                autoFocus={place === 0}
                autoComplete="off"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                className="h-full w-full min-w-0 bg-transparent text-base outline-none select-text"
                value={words[place]}
                onChange={(event) => {
                  const typed = event.target.value.toLowerCase();
                  const found = split(typed);
                  // A space after a word means it is finished.
                  if (found.length > 1 || (found.length === 1 && /\s$/.test(typed))) {
                    return fill(place, found);
                  }
                  setWords(words.map((word, i) => (i === place ? typed.trim() : word)));
                  setProblem("");
                }}
                onPaste={(event) => {
                  const found = split(event.clipboardData.getData("text"));
                  if (found.length < 2) return;
                  event.preventDefault();
                  fill(place, found);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Backspace" && !words[place]) {
                    event.preventDefault();
                    focus(place - 1);
                  }
                  // Enter goes to the next empty box, until there are none and it sends the form.
                  const empty = words.indexOf("");
                  if (event.key === "Enter" && empty !== -1) {
                    event.preventDefault();
                    const next = words.indexOf("", place + 1);
                    focus(next === -1 ? empty : next);
                  }
                }}
              />
            </label>
          </li>
        ))}
      </ol>
    </Step>
  );
}

function WordCard({ words }: { words: string[] }) {
  return (
    <ol className={`${twelve} gap-x-3 rounded-lg bg-foreground/8 px-3 py-4 sm:gap-x-6 sm:px-6`}>
      {PLACES.map((place) => (
        <li key={place} className="flex items-center gap-2 text-base sm:gap-3">
          <span className="w-5 shrink-0 text-right text-foreground/60 tabular-nums">
            {place + 1}
          </span>
          <span className="font-semibold">{words[place]}</span>
        </li>
      ))}
    </ol>
  );
}

/** Every step is this one shape. Only the middle changes, so the title and button never move. */
function Step({
  title,
  line,
  back,
  action,
  ready = true,
  problem = "",
  onAction,
  children,
}: {
  title: string;
  line: string;
  back: () => void;
  action: string;
  ready?: boolean;
  problem?: string;
  onAction: () => void | Promise<void>;
  children: React.ReactNode;
}) {
  // Rests the button while the server answers, so one press asks once.
  const [busy, setBusy] = useState(false);

  return (
    <form
      onSubmit={async (event) => {
        event.preventDefault();
        setBusy(true);
        try {
          await onAction();
        } finally {
          setBusy(false);
        }
      }}
    >
      <button
        type="button"
        aria-label="Back"
        onClick={back}
        className="mb-4 flex size-11 cursor-pointer items-center justify-center rounded-lg bg-foreground/8 transition-colors hover:bg-foreground/12 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground sm:size-10"
      >
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
          className="size-5"
        >
          <path d="m15 18-6-6 6-6" />
        </svg>
      </button>
      {/* Room for a two-line sentence, even when it is one. */}
      <div className="min-h-20">
        <Heading title={title} line={line} />
      </div>
      <div className="mt-6 h-76 sm:h-70">{children}</div>
      {/* Always two lines tall, so a problem does not push the button down. */}
      <p
        role="alert"
        className="flex h-16 items-center justify-center text-center text-[15px] leading-5 text-balance"
      >
        {problem}
      </p>
      <button type="submit" disabled={!ready || busy} className={main}>
        <ArrowLabel>{action}</ArrowLabel>
      </button>
    </form>
  );
}

function split(text: string): string[] {
  return text.toLowerCase().match(/[a-z]+/g) ?? [];
}

/** Three different places, in order. The wrong choices are other words from the same twelve,
 *  so a copy with its words out of order is caught too. */
function threeQuestions(words: string[]): Question[] {
  return shuffle(PLACES)
    .slice(0, 3)
    .sort((a, b) => a - b)
    .map((place) => {
      const others = [...new Set(words)].filter((word) => word !== words[place]);
      return { place, choices: shuffle([words[place], ...shuffle(others).slice(0, 2)]) };
    });
}

/** Only decides what to ask, which is no secret, so ordinary randomness is enough. */
function shuffle<T>(list: T[]): T[] {
  return list
    .map((item) => ({ item, order: Math.random() }))
    .sort((a, b) => a.order - b.order)
    .map(({ item }) => item);
}
