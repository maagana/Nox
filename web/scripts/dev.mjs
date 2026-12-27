// npm run dev: the pages from Next.js, and the Worker that answers for the labyrinths. The
// Worker keeps its own list on this computer, in .wrangler/, so nothing here touches nox.tapt.so.

import { spawn, spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";

// next.config.ts sends /api here.
const PORT = "8787";

// wrangler.jsonc asks for newer rules than the installed wrangler can run on this computer.
const RULES = "2026-10-18";

// The Worker will not start without the folder of built pages, even though it is not used here.
mkdirSync("out", { recursive: true });

const tables = spawnSync("wrangler", ["d1", "migrations", "apply", "nox", "--local"], {
  stdio: ["ignore", "pipe", "pipe"],
  encoding: "utf8",
});
if (tables.status !== 0) {
  console.error(tables.error?.message ?? tables.stdout + tables.stderr);
  console.error("The labyrinth list could not be made. This needs wrangler installed.");
  process.exit(1);
}

const running = [
  spawn(
    "wrangler",
    // The host has to be this one, or the Worker sends every request to https://nox.tapt.so.
    ["dev", "--local", "--port", PORT, "--host", `localhost:${PORT}`]
      .concat("--compatibility-date", RULES, "--log-level", "warn")
      .concat("--show-interactive-dev-session=false"),
    { stdio: ["ignore", "inherit", "inherit"] },
  ),
  spawn("next", ["dev", ...process.argv.slice(2)], { stdio: "inherit" }),
];

const stop = () => running.forEach((one) => one.kill());
process.on("SIGINT", stop);
process.on("SIGTERM", stop);
// Neither is any use alone, so when one ends the other does too.
for (const one of running) one.on("exit", stop);
