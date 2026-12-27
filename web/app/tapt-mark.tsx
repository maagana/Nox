// tapt's six-point star. It takes the text color, so it turns with the theme.
// app/icon.svg is the same shape for the browser tab, which cannot see our theme.
export default function TaptMark({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 866 867"
      fill="currentColor"
      fillRule="evenodd"
      role="img"
      aria-label="tapt"
      className={className}
    >
      <path d="M433 0 291 318 0 203 268 431 4 678 288 542 433 866 578 542 862 678 598 432 865 203 575 318ZM432 448 512 493 433 677 355 493ZM433 193 509 365 507 370 434 411 356 367Z" />
    </svg>
  );
}
