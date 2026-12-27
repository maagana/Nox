// The list of labyrinths. PUT adds one and GET checks that one exists. Both have to be signed
// by the labyrinth's own key, which is how the Worker knows who is asking.

import { signedText } from "../app/enter/signed-text";

/** The parts of a Cloudflare D1 database used here. */
export type Database = {
  prepare(sql: string): {
    bind(...values: unknown[]): { first(): Promise<unknown>; run(): Promise<unknown> };
  };
};

// How far a request's time may be from ours. After that, a copied request is worthless.
const FIVE_MINUTES = 5 * 60 * 1000;

// 32 bytes in base64url. The last letter carries only 4 bits, so just these 16 can end it,
// and a key can be written in only one way.
const ID = /^[\w-]{42}[AEIMQUYcgkosw048]$/;

export async function labyrinth(request: Request, db: Database): Promise<Response> {
  if (request.method !== "PUT" && request.method !== "GET") {
    return no(405, "That cannot be done here.");
  }

  const id = request.headers.get("nox-id") ?? "";
  const time = request.headers.get("nox-time") ?? "";
  const signature = request.headers.get("nox-signature") ?? "";
  if (!(await signed(request, id, time, signature))) return no(401, "The key does not fit.");
  if (!(Math.abs(Date.now() - Number(time)) < FIVE_MINUTES)) {
    return no(401, "Your device's clock is wrong. Set it and try again.");
  }

  if (request.method === "PUT") {
    // Creating it twice is fine, so a lost answer can simply be tried again.
    await db
      .prepare("INSERT INTO labyrinths (id, created) VALUES (?, ?) ON CONFLICT DO NOTHING")
      .bind(id, Date.now())
      .run();
    return answer(200, {});
  }
  const found = await db.prepare("SELECT 1 FROM labyrinths WHERE id = ?").bind(id).first();
  return found ? answer(200, {}) : no(404, "No labyrinth has those words.");
}

async function signed(request: Request, id: string, time: string, signature: string) {
  if (!ID.test(id)) return false;
  try {
    const key = await crypto.subtle.importKey("raw", bytes(id), "Ed25519", false, ["verify"]);
    const text = signedText(request.method, new URL(request.url).pathname, time);
    return await crypto.subtle.verify("Ed25519", key, bytes(signature), text);
  } catch {
    // Not a key or not a signature at all.
    return false;
  }
}

function bytes(base64: string): Uint8Array<ArrayBuffer> {
  const plain = atob(base64.replaceAll("-", "+").replaceAll("_", "/"));
  return Uint8Array.from(plain, (letter) => letter.charCodeAt(0));
}

const no = (status: number, problem: string) => answer(status, { problem });

function answer(status: number, body: object): Response {
  return Response.json(body, { status, headers: { "cache-control": "no-store" } });
}
