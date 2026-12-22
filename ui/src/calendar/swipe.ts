/** Turns the pages of the calendar with a finger, or with two fingers on a trackpad. */

/** Distance that a finger must travel, or less when it is quick. */
const FAR = 70;
const QUICK = 30;
const QUICK_TIME = 250;
/** Way of the trackpad. After a page, what is left of its momentum is ignored. */
const WHEEL = 60;
const WHEEL_REST = 120;

export function swipe(turn: (direction: 1 | -1) => void) {
  return (element: HTMLElement) => {
    let start: { x: number; y: number; at: number } | undefined;
    let sideways: boolean | undefined;
    let offset = 0;

    function show(x: number) {
      offset = x;
      element.style.transform = x ? `translateX(${x}px)` : "";
    }

    function go(direction: 1 | -1) {
      const from = offset;
      show(0);
      turn(direction);
      if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
      // The new page follows the finger from the other side.
      const width = element.clientWidth;
      element.animate(
        [
          {
            transform: `translateX(${direction * (width / 2) + from / 2}px)`,
            opacity: 0,
          },
          { transform: "none", opacity: 1 },
        ],
        { duration: 220, easing: "cubic-bezier(0.2, 0, 0, 1)" },
      );
    }

    function touchstart(event: TouchEvent) {
      const touch = event.touches[0];
      cancel();
      if (!touch || event.touches.length > 1) return;
      start = { x: touch.clientX, y: touch.clientY, at: event.timeStamp };
      sideways = undefined;
    }

    function touchmove(event: TouchEvent) {
      const touch = event.touches[0];
      if (!start || !touch) return;
      const x = touch.clientX - start.x;
      const y = touch.clientY - start.y;
      if (sideways === undefined && Math.hypot(x, y) > 10)
        sideways = Math.abs(x) > Math.abs(y) * 1.5;
      if (sideways) show(x);
    }

    function touchend(event: TouchEvent) {
      const quick = start && event.timeStamp - start.at < QUICK_TIME;
      if (sideways && Math.abs(offset) > (quick ? QUICK : FAR))
        go(offset < 0 ? 1 : -1);
      cancel();
    }

    function cancel() {
      start = undefined;
      show(0);
    }

    let way = 0;
    let resting = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    function wheel(event: WheelEvent) {
      if (event.ctrlKey || Math.abs(event.deltaX) <= Math.abs(event.deltaY))
        return;
      clearTimeout(timer);
      timer = setTimeout(() => {
        way = 0;
        resting = false;
      }, WHEEL_REST);
      if (resting) return;
      way += event.deltaX;
      if (Math.abs(way) < WHEEL) return;
      resting = true;
      go(way > 0 ? 1 : -1);
    }

    const listeners = {
      touchstart,
      touchmove,
      touchend,
      touchcancel: cancel,
      wheel,
    };
    for (const [name, listener] of Object.entries(listeners))
      element.addEventListener(name, listener as EventListener, {
        passive: true,
      });
    return () => {
      clearTimeout(timer);
      for (const [name, listener] of Object.entries(listeners))
        element.removeEventListener(name, listener as EventListener);
    };
  };
}
