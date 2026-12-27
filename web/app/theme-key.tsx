"use client";

import { useEffect } from "react";

// Ctrl+/ switches between dark and light, the same key as in Nox.
export default function ThemeKey() {
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (!event.ctrlKey || event.altKey || event.key !== "/") return;
      event.preventDefault();
      // Holding the keys down would flicker, so only the first press counts.
      if (event.repeat) return;

      const root = document.documentElement;
      const theme = root.dataset.theme === "light" ? "dark" : "light";
      root.dataset.theme = theme;
      try {
        localStorage.setItem("theme", theme);
      } catch {
        // Storage can be blocked. The switch still works, it just isn't remembered.
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  return null;
}
