"use client";

import { useSyncExternalStore } from "react";
import { ArrowLabel, softButton, solidButton } from "../arrow-button";

type Version = { os: string; file?: string };

// A version without a file says "soon". Giving it the file's address is all it takes to offer it.
const VERSIONS: Version[] = [{ os: "Linux" }, { os: "Windows" }, { os: "Mac" }];

const size = "h-12 w-full sm:h-11";

/** Every version, always in the same order, with the visitor's own standing out. */
export default function Versions() {
  // The page is built before anyone visits, so only the browser can tell. Nothing moves when it
  // does, because all that changes is a color.
  const mine = useSyncExternalStore(never, thisComputer, () => undefined);

  return (
    <ul className="flex flex-col gap-3">
      {VERSIONS.map(({ os, file }) => (
        <li key={os}>
          {file ? (
            <a href={file} download className={`${os === mine ? solidButton : softButton} ${size}`}>
              <ArrowLabel>{os}</ArrowLabel>
            </a>
          ) : (
            <p
              className={`flex items-center justify-center gap-2 rounded-lg bg-foreground/8 text-[15px] font-semibold ${size} ${
                os === mine ? "" : "text-foreground/40"
              }`}
            >
              {os} <span className="font-normal text-foreground/40">soon</span>
            </p>
          )}
        </li>
      ))}
    </ul>
  );
}

/** A computer does not change its system while the page is open. */
const never = () => () => {};

/** Nothing for a phone or tablet, which none of these run on. */
function thisComputer(): string | undefined {
  const { userAgent, maxTouchPoints } = navigator;
  // Android also calls itself Linux, and an iPad calls itself a Mac.
  if (/Android|iPhone/.test(userAgent)) return undefined;
  if (/Mac/.test(userAgent)) return maxTouchPoints > 1 ? undefined : "Mac";
  return /Windows|Linux/.exec(userAgent)?.[0];
}
