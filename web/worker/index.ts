// Runs in front of the site. It sends every visitor to one address, https://nox.tapt.so,
// answers for the labyrinths, and hands everything else to the files Next.js built.

import { type Database, labyrinth, type Limiter } from "./labyrinth";

type Env = {
  ASSETS: { fetch(request: Request): Promise<Response> };
  DB: Database;
  CREATING: Limiter;
};

const HOME = "nox.tapt.so";

// Where Nox used to be. They only forward for now, until tapt.so has a page of its own.
const OLD = ["tapt.so", "www.tapt.so"];

const worker = {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const old = OLD.includes(url.hostname);
    const insecure = url.hostname === HOME && url.protocol === "http:";
    if (old || insecure) {
      // Only these two parts change, so the page and any ?query stay the same.
      url.protocol = "https:";
      url.hostname = HOME;
      // Browsers remember a 301 for good, which would keep them away from a later tapt.so.
      return Response.redirect(url.href, old ? 302 : 301);
    }
    if (url.pathname === "/api/labyrinth") return labyrinth(request, env.DB, env.CREATING);
    return env.ASSETS.fetch(request);
  },
};

export default worker;
