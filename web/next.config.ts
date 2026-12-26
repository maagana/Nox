import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // Build plain files into out/. The Cloudflare Worker serves those.
  output: "export",
  turbopack: {
    rules: {
      "*.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
