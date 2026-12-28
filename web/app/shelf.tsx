"use client";

import { useEffect, useState } from "react";
import Empty from "./empty";
import { Page } from "./page-parts";
import Reader from "./reader/reader";

export type Book = { id: string; title: string; words: React.ReactNode };

/** Every book in a labyrinth, by title, and the one that is open. */
export default function Shelf({ books }: { books: Book[] }) {
  // The open book is kept in the browser's history and not in the address. So the back button and a
  // phone's back gesture return to the shelf, a refresh stays in the book, and no title is on show.
  const [id, setId] = useState<string | undefined>(() => history.state?.book);
  const open = books.find((book) => book.id === id);

  useEffect(() => {
    const listen = new AbortController();
    const { signal } = listen;
    addEventListener("popstate", (event) => setId(event.state?.book), { signal });
    addEventListener(
      "keydown",
      // Escape goes back one step, as it does in the desktop app.
      (event) => event.key === "Escape" && history.state?.book && history.back(),
      { signal },
    );
    return () => listen.abort();
  }, []);

  if (books.length === 0) {
    return (
      <Page>
        <h1 className="sr-only">Your labyrinth</h1>
        <Empty />
      </Page>
    );
  }

  return (
    <>
      {/* Hidden rather than taken away, so it is still rolled to the same row on the way back. */}
      <main className={`fixed inset-0 overflow-y-auto p-7 select-none ${open ? "invisible" : ""}`}>
        <h1 className="sr-only">Your labyrinth</h1>
        {/* The desktop app's shelf. A phone is too narrow for two of its books, so there they shrink. */}
        <ul className="grid grid-cols-2 gap-4 sm:grid-cols-[repeat(auto-fill,200px)]">
          {books
            .toSorted((a, b) => a.title.localeCompare(b.title))
            .map(({ id, title }) => (
              <li key={id}>
                <button
                  type="button"
                  onClick={() => {
                    history.pushState({ book: id }, "");
                    setId(id);
                  }}
                  className="flex aspect-[200/304] w-full cursor-pointer items-center justify-center overflow-hidden bg-foreground/18 p-4 font-book text-lg leading-[1.4] wrap-anywhere transition-colors hover:bg-foreground/24 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground light:bg-foreground/13 light:hover:bg-foreground/18"
                >
                  {title}
                </button>
              </li>
            ))}
        </ul>
      </main>
      {open && (
        <Reader key={open.id} id={open.id}>
          {open.words}
        </Reader>
      )}
    </>
  );
}
