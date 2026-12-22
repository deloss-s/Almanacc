/** Follows a finger that moves a message sideways. Until it is lifted nothing else moves. */

/** Movement that tells sideways from up and down. */
const SLOP = 6;
/** Distance that acts, or less when the finger is quick, in px per ms. */
const FAR = 90;
const FAR_SHARE = 0.25;
const QUICK = 28;
const QUICK_SPEED = 0.4;
/** Only the last moments count for the speed. */
const RECENT = 80;

interface Hooks {
  enabled(): boolean;
  /** Whether something happens in this direction. If not, the message barely moves. */
  allowed(x: number): boolean;
  move(x: number, ready: boolean): void;
  /** The finger is gone. `acts` if it went far enough. */
  end(acts: boolean): void;
}

/** Whether a finger that ends at `x` after a move at `speed` has gone far enough. */
export function isFar(x: number, speed: number, width: number): boolean {
  const way = Math.abs(x);
  // Going back means no.
  if (way > QUICK && x * speed < 0 && Math.abs(speed) > QUICK_SPEED)
    return false;
  if (way >= Math.min(FAR, width * FAR_SHARE)) return true;
  return way >= QUICK && speed * Math.sign(x) >= QUICK_SPEED;
}

export function sideways(hooks: Hooks) {
  return (element: HTMLElement) => {
    let start: { id: number; x: number; y: number } | undefined;
    let isSideways = false;
    let offset = 0;
    let trail: { x: number; at: number }[] = [];

    const touchOf = (event: TouchEvent) =>
      [...event.touches].find((touch) => touch.identifier === start?.id);

    function stop(acts: boolean) {
      const was = isSideways;
      start = undefined;
      isSideways = false;
      if (was) hooks.end(acts);
    }

    function touchstart(event: TouchEvent) {
      const touch = event.touches[0];
      // A second finger never deletes anything.
      if (event.touches.length > 1 || !touch) return stop(false);
      if (!hooks.enabled()) return;
      start = { id: touch.identifier, x: touch.clientX, y: touch.clientY };
      offset = 0;
      trail = [];
    }

    function touchmove(event: TouchEvent) {
      const touch = touchOf(event);
      if (!start || !touch) return;
      const x = touch.clientX - start.x;
      const y = touch.clientY - start.y;
      if (!isSideways) {
        if (Math.hypot(x, y) < SLOP) return;
        if (Math.abs(x) <= Math.abs(y)) {
          start = undefined;
          return;
        }
        isSideways = true;
        // The message starts under the finger, without a jump.
        start.x += Math.sign(x) * SLOP;
      }
      // Neither the list nor pulling to refresh may see this finger.
      if (event.cancelable) event.preventDefault();
      event.stopPropagation();
      const way = touch.clientX - start.x;
      offset = hooks.allowed(way) ? way : way * 0.15;
      trail = trail.filter((point) => event.timeStamp - point.at < RECENT);
      trail.push({ x: way, at: event.timeStamp });
      hooks.move(
        offset,
        hooks.allowed(way) && isFar(way, 0, element.clientWidth),
      );
    }

    function touchend(event: TouchEvent) {
      if (!isSideways) return stop(false);
      if (event.cancelable) event.preventDefault();
      const recent = trail.filter(
        (point) => event.timeStamp - point.at < RECENT,
      );
      const [from, to] = [recent[0], recent.at(-1)];
      const speed =
        from && to && to.at > from.at ? (to.x - from.x) / (to.at - from.at) : 0;
      stop(hooks.allowed(offset) && isFar(offset, speed, element.clientWidth));
    }

    const cancel = () => stop(false);

    element.addEventListener("touchstart", touchstart, { passive: true });
    element.addEventListener("touchmove", touchmove, { passive: false });
    element.addEventListener("touchend", touchend);
    element.addEventListener("touchcancel", cancel);
    return () => {
      element.removeEventListener("touchstart", touchstart);
      element.removeEventListener("touchmove", touchmove);
      element.removeEventListener("touchend", touchend);
      element.removeEventListener("touchcancel", cancel);
    };
  };
}
