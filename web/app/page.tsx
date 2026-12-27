import Link from "next/link";
import { ArrowLabel, solidButton } from "./arrow-button";
import Nav from "./nav";

export default function Home() {
  return (
    // Pinned to the window, so there is nothing to scroll.
    <div className="fixed inset-0 overflow-hidden">
      <Nav>
        <Link href="/enter" draggable={false} className={`${solidButton} h-11 px-3.5 sm:h-9`}>
          <ArrowLabel>Nox</ArrowLabel>
        </Link>
      </Nav>
      <main />
    </div>
  );
}
