// The site's button: a word that slides left on hover while an arrow comes in on the right.
// The look and the inside are separate so a link and a real button can both wear it.

const MOTION = "duration-400 ease-spring motion-reduce:transition-none";

const shape = `group flex cursor-pointer items-center justify-center rounded-lg select-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground active:scale-96 transition-[scale] ${MOTION}`;

/** One of these goes on the link or button itself. The caller adds height and side padding. */
export const solidButton = `${shape} bg-foreground text-background`;
export const softButton = `${shape} bg-foreground/8 text-foreground hover:bg-foreground/12`;

/** Goes inside it. */
export function ArrowLabel({ children }: { children: React.ReactNode }) {
  return (
    // The arrow and its gap need 24px. The words keep half on each side, so they are centered at
    // rest, and moving them by 12px opens the whole space without the button changing width.
    <span className="relative flex items-center px-3">
      <span
        className={`text-[15px] leading-[18px] font-semibold whitespace-nowrap transition-[translate] group-hover:-translate-x-3 ${MOTION}`}
      >
        {children}
      </span>
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
        className={`absolute right-0 size-4 translate-x-2.5 opacity-0 transition-[translate,opacity] group-hover:translate-x-0 group-hover:opacity-100 ${MOTION}`}
      >
        <path d="M5 12h14" />
        <path d="m12 5 7 7-7 7" />
      </svg>
    </span>
  );
}
