// Asks the Worker about a labyrinth. The key signs every request, so there is no password and
// no session, and the words and the private key never leave the browser.

import type { Labyrinth } from "./key";
import { signedText } from "./signed-text";

const PATH = "/api/labyrinth";

/** Puts a new labyrinth on the list. Says what went wrong, or nothing. Safe to repeat. */
export const create = (labyrinth: Labyrinth) => ask("PUT", labyrinth);

/** Checks that a labyrinth is on the list. Says what went wrong, or nothing. */
export const find = (labyrinth: Labyrinth) => ask("GET", labyrinth);

async function ask(method: string, { id, key }: Labyrinth): Promise<string> {
  const time = String(Date.now());
  const signature = await crypto.subtle.sign("Ed25519", key, signedText(method, PATH, time));
  let answer: Response;
  try {
    answer = await fetch(PATH, {
      method,
      headers: {
        "nox-id": id,
        "nox-time": time,
        "nox-signature": btoa(String.fromCharCode(...new Uint8Array(signature))),
      },
    });
  } catch {
    return "Nox cannot be reached. Check your connection and try again.";
  }
  if (answer.ok) return "";
  const body: { problem?: string } | null = await answer.json().catch(() => null);
  return body?.problem ?? "Something went wrong at our end. Try again.";
}
