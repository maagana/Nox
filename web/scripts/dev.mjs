// npm run dev: the pages from Next.js, and the Worker that answers for the labyrinths. The
// Worker keeps its own list on this computer, in .wrangler/, so nothing here touches nox.tapt.so.

import { spawn, spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";

// Node runs these files itself. The "wrangler" and "next" commands that npm makes are a different
// kind of file on Windows, one that Node cannot start by name.
const WRANGLER = "node_modules/wrangler/bin/wrangler.js";
const NEXT = "node_modules/next/dist/bin/next";

// next.config.ts sends /api here.
const PORT = "8787";

// wrangler.jsonc asks for newer rules than the installed wrangler can run on this computer.
const RULES = "2026-10-18";

// The Worker will not start without the folder of built pages, even though it is not used here.
mkdirSync("out", { recursive: true });

const tables = spawnSync(
  process.execPath,
  [WRANGLER, "d1", "migrations", "apply", "nox", "--local"],
  { stdio: ["ignore", "pipe", "pipe"], encoding: "utf8" },
);
if (tables.status !== 0) {
  console.error(tables.error?.message ?? tables.stdout + tables.stderr);
  console.error("The labyrinth list could not be made. If wrangler is missing, run npm ci.");
  process.exit(1);
}

const running = [
  spawn(
    process.execPath,
    // The host has to be this one, or the Worker sends every request to https://nox.tapt.so.
    [WRANGLER, "dev", "--local", "--port", PORT, "--host", `localhost:${PORT}`]
      .concat("--compatibility-date", RULES, "--log-level", "warn")
      .concat("--show-interactive-dev-session=false"),
    { stdio: ["ignore", "inherit", "inherit"] },
  ),
  spawn(process.execPath, [NEXT, "dev", ...process.argv.slice(2)], { stdio: "inherit" }),
];

// Both start more programs of their own. On Linux they pass the signal on to them. Windows has no
// such signal, so there taskkill ends each one together with everything it started.
function end(one) {
  if (one.exitCode !== null || one.signalCode !== null) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/pid", String(one.pid), "/t", "/f"], { stdio: "ignore" });
  } else {
    one.kill();
  }
}

const stop = () => running.forEach(end);
process.on("SIGINT", stop);
process.on("SIGTERM", stop);
// Neither is any use alone, so when one ends the other does too.
for (const one of running) one.on("exit", stop);
