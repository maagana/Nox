import Link from "next/link";
import TaptMark from "./tapt-mark";

// The player's bar, with tapt's star in the center. The star leads home.
// Whatever a page puts inside sits on the right.
export default function Nav({ children }: { children?: React.ReactNode }) {
  return (
    <nav className="sticky top-0 z-50 w-full shrink-0 border-b border-foreground/5 bg-background px-4 sm:px-6">
      {/* Equal columns on both sides keep the star in the true center. */}
      <div className="mx-auto grid h-14 w-full max-w-6xl grid-cols-[1fr_auto_1fr] items-center">
        <Link
          href="/"
          draggable={false}
          className="col-start-2 rounded-lg focus-visible:outline-2 focus-visible:outline-foreground"
        >
          <TaptMark className="size-9 select-none" />
        </Link>
        <div className="justify-self-end">{children}</div>
      </div>
    </nav>
  );
}
