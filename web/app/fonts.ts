import { Google_Sans } from "next/font/google";

// Next.js fetches the font once, when it builds, and nox.tapt.so serves it. No visitor's browser
// asks Google for anything.
export const googleSans = Google_Sans({
  weight: ["400", "700"],
  subsets: ["latin"],
  variable: "--font-google-sans",
  display: "swap",
  // Next.js has no measurements for this font to shape a stand-in with.
  adjustFontFallback: false,
});
