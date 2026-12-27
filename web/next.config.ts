import type { NextConfig } from "next";
import { PHASE_DEVELOPMENT_SERVER } from "next/constants";

const shared: NextConfig = {
  turbopack: {
    rules: {
      "*.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default function config(phase: string): NextConfig {
  if (phase === PHASE_DEVELOPMENT_SERVER) {
    // On nox.tapt.so the Worker answers /api itself. Here it runs beside Next.js, started by
    // scripts/dev.mjs. Next.js refuses this next to output: "export", so that is only for builds.
    return {
      ...shared,
      rewrites: async () => [
        { source: "/api/:path*", destination: "http://localhost:8787/api/:path*" },
      ],
    };
  }
  // Build plain files into out/. The Cloudflare Worker serves those.
  return { ...shared, output: "export" };
}
