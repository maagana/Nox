import type { Metadata } from "next";
import { productSans } from "./fonts";
import ThemeKey from "./theme-key";
import "./globals.css";

export const metadata: Metadata = {
  title: "tapt",
};

// Runs before the first paint, so a saved light theme never flashes dark.
// Anything other than "light" is dark, the way Nox first opens.
const RESTORE_THEME = `try{if(localStorage.getItem("theme")==="light")document.documentElement.dataset.theme="light"}catch{}`;

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    // The script may change data-theme before React arrives. That is expected.
    <html
      lang="en"
      data-theme="dark"
      className={`${productSans.variable} antialiased`}
      suppressHydrationWarning
    >
      <head>
        <script dangerouslySetInnerHTML={{ __html: RESTORE_THEME }} />
      </head>
      <body>
        <ThemeKey />
        {children}
      </body>
    </html>
  );
}
