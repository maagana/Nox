// Runs in front of the site. It sends plain http visitors to https, answers for the labyrinths,
// and hands everything else to the files Next.js built.

import { type Database, labyrinth, type Limiter } from "./labyrinth";

type Env = {
  ASSETS: { fetch(request: Request): Promise<Response> };
  DB: Database;
  CREATING: Limiter;
};

const HOME = "nox.tapt.so";

const worker = {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.hostname === HOME && url.protocol === "http:") {
      // Only this part changes, so the page and any ?query stay the same.
      url.protocol = "https:";
      return Response.redirect(url.href, 301);
    }
    if (url.pathname === "/api/labyrinth") return labyrinth(request, env.DB, env.CREATING);
    return env.ASSETS.fetch(request);
  },
};

export default worker;
