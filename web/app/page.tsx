import Enter from "./enter";
import { books } from "./reader/books";
import Shelf from "./shelf";

export default function Home() {
  return (
    <Enter>
      <Shelf books={books} />
    </Enter>
  );
}
