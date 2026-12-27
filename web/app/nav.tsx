import NoxButton from "./nox-button";
import TaptMark from "./tapt-mark";

// The player's bar as signed-out visitors see it, with tapt's star in the center.
export default function Nav() {
  return (
    <nav className="sticky top-0 z-50 w-full shrink-0 border-b border-foreground/5 bg-background px-4 sm:px-6">
      {/* Equal columns on both sides keep the star in the true center. */}
      <div className="mx-auto grid h-14 w-full max-w-6xl grid-cols-[1fr_auto_1fr] items-center">
        <TaptMark className="col-start-2 size-9 select-none" />
        <div className="justify-self-end">
          <NoxButton />
        </div>
      </div>
    </nav>
  );
}
