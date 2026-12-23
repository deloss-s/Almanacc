/** Movements that go on where a finger has let go. The compositor runs them, not the page. */

/** Starts at the speed of the finger and ends softly. */
const RELEASE = "cubic-bezier(0.15, 0.75, 0.25, 1)";
const SHORTEST = 160;
const LONGEST = 340;

/** The user has asked the system for less movement. */
export const isCalm = () =>
  matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Milliseconds for a way in px. `speed` is that of the finger, in px per ms. */
export function timeFor(way: number, speed: number): number {
  // The curve begins about three times as fast as its average.
  const time = (Math.abs(way) * 3) / Math.max(Math.abs(speed), 1.5);
  return Math.max(SHORTEST, Math.min(LONGEST, time));
}

export const sideways = (x: number) => (x ? `translate3d(${x}px, 0, 0)` : "");

/**
 * Moves an element from one place to another and leaves it there. Returns false if something else
 * has stopped it on the way.
 */
export async function glide(
  element: HTMLElement,
  from: number,
  to: number,
  speed = 0,
): Promise<boolean> {
  element.style.transform = sideways(to);
  if (from === to || isCalm()) return true;
  const animation = element.animate(
    [
      { transform: `translate3d(${from}px, 0, 0)` },
      { transform: `translate3d(${to}px, 0, 0)` },
    ],
    { duration: timeFor(to - from, speed), easing: RELEASE },
  );
  return animation.finished.then(
    () => true,
    () => false,
  );
}

/** The last moments of a finger. Only they count for its speed. */
export class Trail {
  #points: { x: number; at: number }[] = [];

  add(x: number, at: number) {
    this.#forget(at);
    this.#points.push({ x, at });
  }

  /** In px per ms. */
  speed(now: number): number {
    this.#forget(now);
    const [from, to] = [this.#points[0], this.#points.at(-1)];
    return from && to && to.at > from.at
      ? (to.x - from.x) / (to.at - from.at)
      : 0;
  }

  #forget(now: number) {
    this.#points = this.#points.filter((point) => now - point.at < 80);
  }
}

/** For `in:` and `out:`. */
export const slideUp = (_: Element, { y = 16, duration = 200 } = {}) => ({
  duration: isCalm() ? 0 : duration,
  css: (t: number, u: number) =>
    `opacity: ${t}; transform: translate3d(0, ${u * u * y}px, 0)`,
});

export const slideAside = (_: Element, { duration = 240 } = {}) => ({
  duration: isCalm() ? 0 : duration,
  css: (_t: number, u: number) =>
    `transform: translate3d(${-100 * u ** 3}%, 0, 0)`,
});

export const dim = (_: Element, { duration = 200 } = {}) => ({
  duration: isCalm() ? 0 : duration,
  css: (t: number) => `opacity: ${t}`,
});
