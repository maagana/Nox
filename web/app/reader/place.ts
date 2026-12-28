// Finds words on the screen. A place is a count of letters from the front of the book, so it means
// the same words at any window size, where a page number would not.

export class Places {
  readonly words: string;
  private nodes: Text[] = [];
  private starts: number[] = [];

  /** `flow` holds the whole book, laid out by the browser as one long row of pages. */
  constructor(private flow: HTMLElement) {
    const walk = document.createTreeWalker(flow, NodeFilter.SHOW_TEXT);
    let length = 0;
    while (walk.nextNode()) {
      const node = walk.currentNode as Text;
      this.nodes.push(node);
      this.starts.push(length);
      length += node.length;
    }
    this.words = this.nodes.map((node) => node.data).join("");
  }

  /** From one page to the next, in pixels. */
  step(): number {
    return this.flow.getBoundingClientRect().width + parseFloat(getComputedStyle(this.flow).columnGap);
  }

  lastPage(): number {
    return this.pageOf(this.words.length - 1);
  }

  pageOf(place: number): number {
    const front = this.flow.getBoundingClientRect().left;
    // A space where a line breaks takes no room, so the next letter answers for it.
    for (let at = Math.max(0, place); at < this.words.length; at++) {
      const box = this.range(at, at + 1).getClientRects()[0];
      if (box) return Math.floor((box.left - front + 1) / this.step());
    }
    return 0;
  }

  /** The first letter on a page. Halving the book each time takes about 17 looks, not 150,000. */
  firstOn(page: number): number {
    let low = 0;
    let high = this.words.length - 1;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (this.pageOf(middle) < page) low = middle + 1;
      else high = middle;
    }
    return low;
  }

  range(from: number, to: number): Range {
    const range = document.createRange();
    range.setStart(...this.spot(from));
    // The end belongs to the letter before it, or it could fall in the next paragraph.
    const [node, offset] = this.spot(to - 1);
    range.setEnd(node, offset + 1);
    return range;
  }

  /** The place of a spot the browser names, or nothing if it is outside the book. */
  placeOf(node: Node | null, offset: number): number | undefined {
    if (!node || !this.flow.contains(node)) return undefined;
    const before = document.createRange();
    before.setStart(this.flow, 0);
    before.setEnd(node, offset);
    return before.toString().length;
  }

  private spot(place: number): [Text, number] {
    let low = 0;
    let high = this.starts.length - 1;
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if (this.starts[middle] <= place) low = middle;
      else high = middle - 1;
    }
    return [this.nodes[low], place - this.starts[low]];
  }
}
