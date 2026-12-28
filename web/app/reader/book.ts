// Reads a book's words the way the desktop app does: a blank line ends a paragraph, a paragraph
// starting with "CHAPTER " is a label, the one after it is the title, and ‹ › hold italics.

export type Role = "label" | "title" | "break" | "verse" | "opening" | "body";
export type Block = { role: Role; parts: { text: string; italic: boolean }[] };

export function blocks(words: string): Block[] {
  let before: Role = "title";
  return words
    .trim()
    .split(/\n{2,}/)
    .map((text) => {
      const role = roleOf(text, before);
      before = role;
      return { role, parts: parts(text) };
    });
}

function roleOf(text: string, before: Role): Role {
  if (text.startsWith("CHAPTER ")) return "label";
  if (before === "label") return "title";
  if (/^[*\s]+$/.test(text)) return "break";
  if (text.includes("\n")) return "verse";
  // The first paragraph after a pause. It has no indent, because nothing comes before it.
  return before === "title" || before === "break" ? "opening" : "body";
}

/** Splitting on both marks leaves plain and italic text taking turns. */
function parts(text: string): Block["parts"] {
  return text
    .split(/[‹›]/)
    .map((part, i) => ({ text: part, italic: i % 2 === 1 }))
    .filter((part) => part.text);
}
