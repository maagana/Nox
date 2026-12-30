/** The Vincire symbol turned upside down. Same path as public/nox.svg, in the color of the text. */
export default function NoxMark({ className = "" }: { className?: string }) {
  return (
    // The title under it already says Nox, so screen readers skip this.
    <svg viewBox="254 0 359 502" fill="currentColor" fillRule="evenodd" aria-hidden="true" className={className}>
      <path d="M 433 502 L 612.3 100.5 L 433.9 0.3 L 254.2 101.7 Z M 433 309 L 509 137 L 507 132 L 434 91 L 356 135 Z" />
    </svg>
  );
}
