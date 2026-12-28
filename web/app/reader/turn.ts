// How pages move, and nothing about what is on them. A position is a number of pages: 3 is the
// fourth page at rest, 3.5 is halfway to the next. The numbers are the desktop app's.

/** One page trading places with the next, in seconds. */
const TURN = 0.34;
/** Pages a second while an arrow key is held, and how gently it gets up to that. */
const HELD = 5;
const RAMP = 0.12;
/** How much of a page a finger has to move before letting go turns it. */
const ENOUGH = 0.08;

type Glide = { from: number; to: number; start: number; seconds: number };
type Flow = { way: number; speed: number; last: number };

export class Turner {
  at = 0;
  private goal = 0;
  private glide?: Glide;
  private flow?: Flow;
  private home?: number;
  private frame = 0;

  constructor(
    /** The number of the last page. */
    private last: () => number,
    private show: (at: number) => void,
    private rested: (page: number) => void,
  ) {}

  /** Straight there, for opening a book or changing the size of the window. */
  jump(page: number) {
    this.stop();
    this.at = this.goal = this.inside(page);
    this.show(this.at);
  }

  /** One more page. Pressed during a turn, it moves the destination, and nothing waits. */
  turn(way: number) {
    this.release();
    this.aim(this.goal + way);
  }

  hold(way: number) {
    if (this.flow || this.home !== undefined) return;
    // The book ends within a page. That is an ordinary turn, and only the first press asks for it.
    const end = this.end(way);
    if (Math.abs(end - this.at) <= 1) {
      if (this.goal !== end) this.aim(end);
      return;
    }
    this.flow = { way, speed: Math.max(0, this.velocity() * way), last: performance.now() };
    this.glide = undefined;
    this.wake();
  }

  /** The key came up. Finishes the page in motion, slowing from the speed it already has. */
  release() {
    const flow = this.flow;
    if (!flow) return;
    this.settle(flow, flow.way > 0 ? Math.ceil(this.at - 0.001) : Math.floor(this.at + 0.001));
  }

  /** A finger moves the page itself, one page each way at most. */
  drag(by: number) {
    if (this.home === undefined) {
      this.stop();
      this.home = Math.round(this.at);
    }
    this.at = this.inside(clamp(this.at + by, this.home - 1, this.home + 1));
    this.show(this.at);
  }

  drop() {
    if (this.home === undefined) return;
    const moved = this.at - this.home;
    const page = this.home + (Math.abs(moved) > ENOUGH ? Math.sign(moved) : 0);
    this.home = undefined;
    this.aim(page);
  }

  stop() {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.glide = this.flow = this.home = undefined;
  }

  private aim(page: number) {
    const velocity = this.velocity();
    this.goal = this.inside(page);
    const distance = this.goal - this.at;
    if (Math.abs(distance) < 0.001) return this.finish();
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      this.at = this.goal;
      return this.finish();
    }
    // A page already moving that way keeps its speed when that gets it there sooner. The curve
    // below starts at three times its average speed, which is where the 3 comes from.
    const usual = TURN * Math.abs(distance);
    const matched = velocity * distance > 0 ? (3 * distance) / velocity : usual;
    this.start(clamp(Math.min(matched, usual), 0.05, 8));
  }

  private settle(flow: Flow, page: number) {
    this.flow = undefined;
    this.goal = this.inside(page);
    const distance = Math.abs(this.goal - this.at);
    if (distance < 0.001) return this.finish();
    this.start(clamp((3 * distance) / Math.max(flow.speed, 0.001), 0.05, 0.6));
  }

  private start(seconds: number) {
    this.glide = { from: this.at, to: this.goal, start: performance.now(), seconds };
    this.wake();
  }

  private finish() {
    this.stop();
    this.at = this.goal;
    this.show(this.at);
    this.rested(this.goal);
  }

  private velocity(): number {
    if (this.flow) return this.flow.speed * this.flow.way;
    if (!this.glide) return 0;
    const { from, to, seconds } = this.glide;
    return ((to - from) * 3 * (1 - this.through()) ** 2) / seconds;
  }

  /** How far through the glide this moment is, from 0 to 1. */
  private through(): number {
    const { start, seconds } = this.glide!;
    return clamp((performance.now() - start) / 1000 / seconds, 0, 1);
  }

  private wake() {
    if (!this.frame) this.frame = requestAnimationFrame(this.step);
  }

  private step = () => {
    this.frame = 0;
    if (this.flow) this.stepFlow(this.flow);
    else if (this.glide) {
      const { from, to } = this.glide;
      const t = this.through();
      if (t === 1) return this.finish();
      // Leaves at once, and spends the rest of the turn coming to rest.
      this.at = from + (to - from) * (1 - (1 - t) ** 3);
    }
    this.show(this.at);
    if (this.flow || this.glide) this.wake();
  };

  private stepFlow(flow: Flow) {
    const now = performance.now();
    // A late frame moves only a little, so the pages never leap.
    const passed = Math.min((now - flow.last) / 1000, 0.05);
    flow.last = now;
    flow.speed += (HELD - flow.speed) * (1 - Math.exp(-passed / RAMP));
    const end = this.end(flow.way);
    // The last page is an ordinary turn, so the book closes softly.
    if (Math.abs(end - this.at) <= 1) return this.settle(flow, end);
    this.at += flow.way * flow.speed * passed;
  }

  private end(way: number): number {
    return way > 0 ? this.last() : 0;
  }

  private inside(page: number): number {
    return clamp(page, 0, this.last());
  }
}

function clamp(value: number, low: number, high: number): number {
  return Math.min(Math.max(value, low), high);
}
