// The published standards that turn recovery words into a key. Each function is one of them,
// followed exactly, so any library that knows the standards gets the same key.

type Bytes = Uint8Array<ArrayBuffer>;

const utf8 = (text: string): Bytes => new TextEncoder().encode(text);

/** BIP-39: the words, stretched into a 64-byte seed. There is no extra passphrase. */
export async function bip39Seed(words: string[]): Promise<Bytes> {
  const sentence = await crypto.subtle.importKey("raw", utf8(words.join(" ")), "PBKDF2", false, [
    "deriveBits",
  ]);
  const seed = await crypto.subtle.deriveBits(
    { name: "PBKDF2", hash: "SHA-512", salt: utf8("mnemonic"), iterations: 2048 },
    sentence,
    512,
  );
  return new Uint8Array(seed);
}

/** SLIP-0010: walks from the seed down a path to one Ed25519 private key. Every number in the
 *  path has to be hardened, because Ed25519 has no other kind. */
export async function slip10(seed: Bytes, path: number[]): Promise<Bytes> {
  let node = await hmacSha512(utf8("ed25519 seed"), seed);
  for (const index of path) {
    // The left half of a node is its key, the right half its chain code.
    const data = new Uint8Array(37);
    data.set(node.subarray(0, 32), 1);
    new DataView(data.buffer).setUint32(33, index);
    node = await hmacSha512(node.slice(32), data);
  }
  return node.slice(0, 32);
}

/** SLIP-0013: the path of the key for signing in to one address. Another index gives the same
 *  address another key. */
export async function slip13(address: string, index = 0): Promise<number[]> {
  const uri = utf8(address);
  const data = new Uint8Array(4 + uri.length);
  // Little-endian here and below, unlike SLIP-0010.
  new DataView(data.buffer).setUint32(0, index, true);
  data.set(uri, 4);
  const hash = new DataView(await crypto.subtle.digest("SHA-256", data));
  return [hardened(13), ...[0, 4, 8, 12].map((at) => hardened(hash.getUint32(at, true)))];
}

/** Sets the highest bit. The shift turns JavaScript's signed answer back into a plain number. */
function hardened(index: number): number {
  return (index | 0x80000000) >>> 0;
}

async function hmacSha512(key: Bytes, data: Bytes): Promise<Bytes> {
  const hmac = { name: "HMAC", hash: "SHA-512" };
  const signer = await crypto.subtle.importKey("raw", key, hmac, false, ["sign"]);
  return new Uint8Array(await crypto.subtle.sign("HMAC", signer, data));
}
