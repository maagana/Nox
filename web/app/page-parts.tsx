// What every screen is made of, so the 404 looks like the rest of Nox.

/** The whole window, with whatever is on it in the center. */
export function Page({ children }: { children: React.ReactNode }) {
  return (
    // At least as tall as the window, and taller only if the window is too short to hold it.
    <main className="relative flex min-h-dvh items-center justify-center px-6 py-8">
      {children}
    </main>
  );
}

/** A title, and one quiet sentence under it. */
export function Heading({ title, line }: { title: string; line: string }) {
  return (
    <div className="text-center">
      <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
      <p className="mt-1 text-[15px] leading-[22px] text-balance text-foreground/60">{line}</p>
    </div>
  );
}
