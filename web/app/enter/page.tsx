import type { Metadata } from "next";
import Nav from "../nav";
import Enter from "./enter";

export const metadata: Metadata = {
  title: "Nox",
};

export default function EnterPage() {
  return (
    // At least as tall as the window, and taller only if the window is too short to hold it.
    <div className="flex min-h-dvh flex-col">
      <Nav />
      <main className="flex flex-1 items-center justify-center px-6 py-16">
        <Enter />
      </main>
    </div>
  );
}
