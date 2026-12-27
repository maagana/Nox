// The player's nav button, saying Nox. On hover the word slides left and an arrow comes in
// on the right. It does nothing when pressed until there is a login to send people to.

const MOTION = "duration-400 ease-spring motion-reduce:transition-none";

export default function NoxButton() {
  return (
    <button
      type="button"
      className={`group relative flex h-11 cursor-pointer items-center justify-center rounded-lg bg-foreground px-3.5 text-background select-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground active:scale-96 sm:h-9 transition-[scale] ${MOTION}`}
    >
      {/* The arrow and its gap need 24px. The word keeps half on each side, so it is centered at
          rest, and moving it by 12px opens the whole space without the button changing width. */}
      <span
        className={`mx-3 text-[15px] leading-[18px] font-semibold transition-[translate] group-hover:-translate-x-3 ${MOTION}`}
      >
        Nox
      </span>
      <svg
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
        className={`absolute right-3.5 size-4 translate-x-2.5 opacity-0 transition-[translate,opacity] group-hover:translate-x-0 group-hover:opacity-100 ${MOTION}`}
      >
        <path d="M5 12h14" />
        <path d="m12 5 7 7-7 7" />
      </svg>
    </button>
  );
}
