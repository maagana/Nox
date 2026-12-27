// A labyrinth's twelve words, and the key they make. All of it happens in the browser.
//
// The words are only a way to write down 16 random bytes. The bytes make the key, so the
// same words open the same labyrinth on any device, and nobody has to issue or store them.

import { WORDS } from "./words";

const WORD_COUNT = 12;

export type Read = { secret: Uint8Array<ArrayBuffer> } | { problem: string };

export type Labyrinth = {
  /** The public half of the key. Safe to show and to store. It names the labyrinth. */
  id: string;
  /** The private half. It can sign, but the browser will not give its bytes back. */
  key: CryptoKey;
};

export async function newWords(): Promise<string[]> {
  return toWords(crypto.getRandomValues(new Uint8Array(16)));
}

/** 128 random bits and 4 check bits make 132, which is 11 for each of the 12 words. */
export async function toWords(secret: Uint8Array<ArrayBuffer>): Promise<string[]> {
  const bits = toBits(secret) + (await checkBits(secret));
  return Array.from({ length: WORD_COUNT }, (_, i) => {
    return WORDS[parseInt(bits.slice(i * 11, i * 11 + 11), 2)];
  });
}

/** Takes the words however they were pasted: on lines, with numbers, with commas. */
export async function readWords(text: string): Promise<Read> {
  const words = text.toLowerCase().match(/[a-z]+/g) ?? [];
  const unknown = words.find((word) => !WORDS.includes(word));
  if (unknown) return { problem: `“${unknown}” is not one of the words Nox uses.` };
  if (words.length !== WORD_COUNT) {
    const count = words.length === 1 ? "1 word" : `${words.length} words`;
    return { problem: `That is ${count}. A labyrinth has ${WORD_COUNT}.` };
  }

  const bits = words.map((word) => WORDS.indexOf(word).toString(2).padStart(11, "0")).join("");
  const secret = Uint8Array.from({ length: 16 }, (_, i) => {
    return parseInt(bits.slice(i * 8, i * 8 + 8), 2);
  });
  // Catches most slips, such as two words swapped.
  if (bits.slice(128) !== (await checkBits(secret))) {
    return { problem: "Those words do not fit together. Check the spelling and the order." };
  }
  return { secret };
}

export async function openLabyrinth(secret: Uint8Array<ArrayBuffer>): Promise<Labyrinth> {
  // The label keeps this key apart from anything else made from the same words, a crypto
  // wallet included. Another label can make another key later, for encrypting the books.
  const root = await crypto.subtle.importKey("raw", secret, "HKDF", false, ["deriveBits"]);
  const label = new TextEncoder();
  const seed = await crypto.subtle.deriveBits(
    {
      name: "HKDF",
      hash: "SHA-256",
      salt: label.encode("nox labyrinth"),
      info: label.encode("sign v1"),
    },
    root,
    256,
  );

  // Browsers only take a bare Ed25519 seed inside this fixed wrapper (PKCS #8, RFC 8410).
  const wrapped = new Uint8Array([
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
    ...new Uint8Array(seed),
  ]);
  // Read once as a key that can be exported, to learn its public half, then kept as one that cannot.
  const open = await crypto.subtle.importKey("pkcs8", wrapped, "Ed25519", true, ["sign"]);
  const { x } = await crypto.subtle.exportKey("jwk", open);
  if (!x) throw new Error("the key has no public half");
  const key = await crypto.subtle.importKey("pkcs8", wrapped, "Ed25519", false, ["sign"]);
  return { id: x, key };
}

function toBits(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(2).padStart(8, "0")).join("");
}

async function checkBits(secret: Uint8Array<ArrayBuffer>): Promise<string> {
  return toBits(new Uint8Array(await crypto.subtle.digest("SHA-256", secret))).slice(0, 4);
}
