import { readFileSync } from "node:fs";
import { join } from "node:path";
import { type Block, blocks, type Role } from "./book";
import "./reader.css";
import Reader from "./reader";

// A trial of the reader on its own, with one book built in: Alice's Adventures in Wonderland,
// which is in the public domain. It is read when the site is built, so no visitor waits for it.
const WORDS = readFileSync(join(process.cwd(), "app/reader/alice.txt"), "utf8");

// The first line of a chapter's body hangs off nothing, so only later paragraphs are indented.
const looks: Record<Role, string> = {
  label: "break-before-column break-after-avoid pt-[15%] text-center text-[15px] tracking-[0.18em] first:break-before-auto",
  title: "mt-3 mb-[15%] break-after-avoid text-center text-[26px] leading-tight text-balance",
  break: "my-[1.5em] text-center tracking-[0.5em]",
  verse: "my-[1em] break-inside-avoid pl-[1.5em] whitespace-pre-wrap",
  opening: "text-pretty",
  body: "indent-[1.5em] text-pretty",
};

export default function ReaderPage() {
  return (
    <Reader>
      {blocks(WORDS).map((block, i) => (
        <Paragraph key={i} {...block} />
      ))}
    </Reader>
  );
}

function Paragraph({ role, parts }: Block) {
  const Tag = role === "title" ? "h2" : "p";
  return (
    <Tag className={looks[role]}>
      {parts.map(({ text, italic }, i) => (italic ? <em key={i}>{text}</em> : text))}
    </Tag>
  );
}
