import Nav from "./nav";

export default function Home() {
  return (
    // Pinned to the window, so there is nothing to scroll.
    <div className="fixed inset-0 overflow-hidden">
      <Nav />
      <main />
    </div>
  );
}
