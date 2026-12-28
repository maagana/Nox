import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Book } from "../shelf";
import { type Block, blocks, type Role } from "./book";

// What stands in every labyrinth until the converter can bring in real books: Alice, which is in the
// public domain, and a short story written to test Nox. Both are read when the site is built.
const FILES = [
  { id: "alice", title: "Alice’s Adventures in Wonderland" },
  { id: "lamp", title: "The Lamp at Harrow Point" },
];

export const books: Book[] = FILES.map(({ id, title }) => ({ id, title, words: set(read(id)) }));

function read(id: string): string {
  // Git on Windows may write the file with its own line endings.
  return readFileSync(join(process.cwd(), `app/reader/${id}.txt`), "utf8").replaceAll("\r\n", "\n");
}

// The first line of a chapter's body hangs off nothing, so only later paragraphs are indented.
const looks: Record<Role, string> = {
  label: "break-before-column break-after-avoid pt-[15%] text-center text-[15px] tracking-[0.18em] first:break-before-auto",
  title: "mt-3 mb-[15%] break-after-avoid text-center text-[26px] leading-tight text-balance",
  break: "my-[1.5em] text-center tracking-[0.5em]",
  verse: "my-[1em] break-inside-avoid pl-[1.5em] whitespace-pre-wrap",
  opening: "text-pretty",
  body: "indent-[1.5em] text-pretty",
};

/** Sets a book's words as paragraphs, for the reader to turn into pages. */
function set(words: string): React.ReactNode {
  return blocks(words).map((block, i) => <Paragraph key={i} {...block} />);
}

function Paragraph({ role, parts }: Block) {
  const Tag = role === "title" ? "h2" : "p";
  return (
    <Tag className={looks[role]}>
      {parts.map(({ text, italic }, i) => (italic ? <em key={i}>{text}</em> : text))}
    </Tag>
  );
}
