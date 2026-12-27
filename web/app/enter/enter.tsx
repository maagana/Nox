"use client";

import { useState } from "react";
import { ArrowLabel, outlineButton, solidButton } from "../arrow-button";
import { newWords, openLabyrinth, readWords } from "./key";

type Step =
  | { at: "door" }
  | { at: "words"; words: string[] }
  | { at: "confirm"; words: string[]; ask: number[] }
  | { at: "import" }
  | { at: "inside"; id: string };

const UNSUPPORTED = "This browser cannot make the key. Try a newer one.";

const main = `${solidButton} h-11 px-6 sm:h-10`;
const second = `${outlineButton} h-11 px-6 sm:h-10`;
const quiet =
  "h-11 cursor-pointer rounded-lg px-4 text-[15px] text-foreground/60 transition-colors select-none hover:text-foreground focus-visible:outline-2 focus-visible:outline-foreground sm:h-10";
// 16px text, because phones zoom the page in on anything smaller.
const field =
  "w-full rounded-lg border border-foreground/20 bg-transparent px-3 text-base outline-none focus:border-foreground/60";
// The words are a secret, so the browser should not remember, correct or spell-check them.
const secretInput = {
  autoComplete: "off",
  autoCapitalize: "none",
  autoCorrect: "off",
  spellCheck: false,
} as const;

// Walks someone from the door to an open labyrinth. Nothing is sent or saved yet, so
// leaving the page forgets everything.
export default function Enter() {
  const [step, setStep] = useState<Step>({ at: "door" });
  const [problem, setProblem] = useState("");

  function go(next: Step) {
    setProblem("");
    setStep(next);
  }

  async function open(text: string) {
    const read = await readWords(text);
    if ("problem" in read) return setProblem(read.problem);
    try {
      go({ at: "inside", id: (await openLabyrinth(read.secret)).id });
    } catch {
      setProblem(UNSUPPORTED);
    }
  }

  if (step.at === "door") {
    return (
      <Room title="Nox" line="Enter your labyrinth">
        {/* Stretched, so both are as wide as the longer one. */}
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
      </Room>
    );
  }

  if (step.at === "words") {
    const { words } = step;
    return (
      <Room title="Your twelve words" line="Write them down, in order">
        {/* Down the left column, then down the right. */}
        <ol className="grid w-full grid-flow-col grid-cols-2 grid-rows-6 gap-x-4 gap-y-2 rounded-lg border border-foreground/20 px-4 py-5 sm:gap-x-8 sm:px-6">
          {words.map((word, i) => (
            <li key={i} className="flex gap-2 text-base sm:gap-3">
              <span className="w-5 shrink-0 text-right text-foreground/50 tabular-nums select-none">
                {i + 1}
              </span>
              <span className="font-semibold">{word}</span>
            </li>
          ))}
        </ol>
        <p className="text-center text-[15px] text-foreground/60">
          They are the only way in. Anyone who has them can enter, and nobody can replace them if
          they are lost.
        </p>
        <div className="flex flex-col items-center gap-2">
          <button
            type="button"
            className={main}
            onClick={() => go({ at: "confirm", words, ask: threePlaces() })}
          >
            <ArrowLabel>I wrote them down</ArrowLabel>
          </button>
          <button type="button" className={quiet} onClick={() => go({ at: "door" })}>
            Back
          </button>
        </div>
      </Room>
    );
  }

  if (step.at === "confirm") {
    const { words, ask } = step;
    return (
      <Room title="Check your copy" line="Fill in three of the words">
        <form
          className="flex w-full flex-col items-center gap-7"
          onSubmit={(event) => {
            event.preventDefault();
            const typed = new FormData(event.currentTarget);
            const wrong = ask.find(
              (i) => String(typed.get(`word-${i}`)).trim().toLowerCase() !== words[i],
            );
            if (wrong !== undefined) return setProblem(`Word ${wrong + 1} does not match.`);
            void open(words.join(" "));
          }}
        >
          <div className="flex w-full flex-col gap-3">
            {ask.map((i, order) => (
              <label key={i} className="flex items-center gap-4 text-[15px]">
                <span className="w-16 shrink-0 text-foreground/60">Word {i + 1}</span>
                <input
                  name={`word-${i}`}
                  type="text"
                  autoFocus={order === 0}
                  className={`${field} h-11`}
                  {...secretInput}
                />
              </label>
            ))}
          </div>
          <Problem text={problem} />
          <div className="flex flex-col items-center gap-2">
            <button type="submit" className={main}>
              <ArrowLabel>Enter</ArrowLabel>
            </button>
            <button type="button" className={quiet} onClick={() => go({ at: "words", words })}>
              See the words again
            </button>
          </div>
        </form>
      </Room>
    );
  }

  if (step.at === "import") {
    return (
      <Room title="Your twelve words" line="Type or paste them, in order">
        <form
          className="flex w-full flex-col items-center gap-7"
          onSubmit={(event) => {
            event.preventDefault();
            void open(String(new FormData(event.currentTarget).get("words")));
          }}
        >
          <textarea
            name="words"
            rows={4}
            autoFocus
            aria-label="Your twelve words"
            className={`${field} resize-none py-3`}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.shiftKey) return;
              event.preventDefault();
              event.currentTarget.form?.requestSubmit();
            }}
            {...secretInput}
          />
          <p className="text-center text-[15px] text-foreground/60">
            Only words that Nox gave you. Never enter the words of a crypto wallet here.
          </p>
          <Problem text={problem} />
          <div className="flex flex-col items-center gap-2">
            <button type="submit" className={main}>
              <ArrowLabel>Enter</ArrowLabel>
            </button>
            <button type="button" className={quiet} onClick={() => go({ at: "door" })}>
              Back
            </button>
          </div>
        </form>
      </Room>
    );
  }

  return (
    <Room title="You are in" line="This labyrinth is yours">
      {/* The public half of the key, so it is fine to show. The same words always give the same one. */}
      <p className="font-mono text-sm break-all text-foreground/60 text-center">{step.id}</p>
      <p className="text-center text-[15px] text-foreground/60">
        Nothing is saved yet. Leaving this page forgets it, and your words will bring it back.
      </p>
      <button type="button" className={quiet} onClick={() => go({ at: "door" })}>
        Leave
      </button>
    </Room>
  );
}

function Room({
  title,
  line,
  children,
}: {
  title: string;
  line: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex w-full max-w-sm flex-col items-center gap-7">
      <div className="text-center text-[22px] leading-tight">
        <h1 className="font-semibold tracking-tight">{title}</h1>
        <p className="text-foreground/50">{line}</p>
      </div>
      {children}
    </div>
  );
}

function Problem({ text }: { text: string }) {
  if (!text) return null;
  return (
    <p role="alert" className="text-center text-[15px]">
      {text}
    </p>
  );
}

/** Three different places among the twelve, in order. */
function threePlaces(): number[] {
  const places = new Set<number>();
  while (places.size < 3) places.add(crypto.getRandomValues(new Uint8Array(1))[0] % 12);
  return [...places].sort((a, b) => a - b);
}
