// Highlights: which words, which ink, and what one key does to them. A word has one ink or none,
// and the newest wins. The same rules as reader/src/highlight.rs.

/** In the order H goes through them. Their colors are in reader.css. */
export const INKS = ["yellow", "orange", "purple", "blue", "green"] as const;

export type Ink = (typeof INKS)[number];
export type Highlight = { from: number; to: number; ink: Ink };

/** One set of words going round the inks as H is pressed. */
export type Cycle = { from: number; to: number; ink?: Ink; before: Highlight[] };

/** Starts from the ink the words already share, so the next press is always the next ink. */
export function cycleOn(from: number, to: number, words: string, all: Highlight[]): Cycle | undefined {
  const bare = trim(from, to, words);
  if (!bare) return undefined;
  const whole = all.find((one) => one.from <= bare.from && bare.to <= one.to);
  return { ...bare, ink: whole?.ink, before: all };
}

export function cycleAt(place: number, words: string, all: Highlight[]): Cycle | undefined {
  const one = all.find((one) => one.from <= place && place <= one.to);
  return one && cycleOn(one.from, one.to, words, all);
}

/** Every ink in turn, then plain, then the first again. Each is laid over what was there before
 *  the first press, so passing through an ink leaves nothing behind. */
export function press(cycle: Cycle, words: string): Highlight[] {
  cycle.ink = INKS[cycle.ink ? INKS.indexOf(cycle.ink) + 1 : 0];
  return lay(cycle, words);
}

function lay({ from, to, ink, before }: Cycle, words: string): Highlight[] {
  // Whatever was there gives way, and keeps the words on either side.
  const all = before.flatMap((one) =>
    [
      { from: one.from, to: Math.min(one.to, from) },
      { from: Math.max(one.from, to), to: one.to },
    ].flatMap((left) => {
      const bare = trim(left.from, left.to, words);
      const whole = left.from === one.from && left.to === one.to;
      // Beside another ink a leftover space closes the gap. Beside plain words it sticks out.
      return bare ? [{ ...(ink || whole ? left : bare), ink: one.ink }] : [];
    }),
  );
  if (!ink) return all;

  // Two of the same ink that touch are one.
  const joins = (one: Highlight) => one.ink === ink && (one.to === from || one.from === to);
  const joined = all.filter(joins);
  return [
    ...all.filter((one) => !joins(one)),
    {
      from: Math.min(from, ...joined.map((one) => one.from)),
      to: Math.max(to, ...joined.map((one) => one.to)),
      ink,
    },
  ];
}

/** Without the spaces at its ends, which a drag often catches. */
function trim(from: number, to: number, words: string): { from: number; to: number } | undefined {
  if (from >= to) return undefined;
  const text = words.slice(from, to);
  const start = from + text.length - text.trimStart().length;
  const end = start + text.trim().length;
  return start < end ? { from: start, to: end } : undefined;
}
