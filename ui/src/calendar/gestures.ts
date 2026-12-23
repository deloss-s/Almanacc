/**
 * Fingers on the calendar. One turns the page, and the next page follows it. Two change how much
 * fits: up and down the height of the hours, sideways the number of days.
 */

import { flushSync } from "svelte";
import { glide, isCalm, sideways, Trail } from "../lib/motion";

const SLOP = 8;
/** Share of the width that turns the page, or less when the finger is quick, in px per ms. */
const FAR = 0.3;
const QUICK = 16;
const QUICK_SPEED = 0.3;
/** Way of the trackpad. After a page, what is left of its momentum is ignored. */
const WHEEL = 60;
const WHEEL_REST = 120;
/** How far two fingers move apart for the next view. */
const STEP = 1.35;

/** Height of an hour in px. */
export const HOUR = 48;
const TALLEST = 240;

interface Hooks {
  turn(direction: 1 | -1): void;
  hour(): number;
  setHour(height: number): void;
  /** Shows fewer days (1) or more (-1). `day` is the one between the fingers. */
  step(direction: 1 | -1, day: string | undefined): boolean;
}

/** The height of an hour that fits: a whole day fills the screen at the least. */
export const fittingHour = (height: number, room: number) =>
  Math.max(Math.min(HOUR, Math.max(16, room / 24)), Math.min(TALLEST, height));

/** Whether a finger that ends at `x` after a move at `speed` turns the page. */
export function isTurned(x: number, speed: number, width: number): boolean {
  if (Math.abs(x) < QUICK) return false;
  if (Math.abs(speed) >= QUICK_SPEED) return x * speed > 0;
  return Math.abs(x) >= width * FAR;
}

let turnShown: ((direction: 1 | -1) => void) | undefined;

/** Turns the page as a finger would. Returns false when there are no pages. */
export function turnPage(direction: 1 | -1): boolean {
  turnShown?.(direction);
  return turnShown !== undefined;
}

/** For the element around `.track`, in which the pages are. */
export function gestures(hooks: Hooks) {
  return (element: HTMLElement) => {
    const track = () => element.querySelector<HTMLElement>(":scope > .track");
    const grid = () =>
      element.querySelector<HTMLElement>(".page:not([inert]) .time-grid");

    let start: { x: number; y: number; id: number } | undefined;
    let isSideways = false;
    let offset = 0;
    let trail = new Trail();
    /** Ends the running animation at once. */
    let settle: (() => void) | undefined;

    /** The neighbours show the same hours. */
    function alignPages() {
      const top = grid()?.scrollTop;
      if (top === undefined) return;
      for (const other of element.querySelectorAll<HTMLElement>(
        ".page[inert] .time-grid",
      ))
        other.scrollTop = top;
    }

    function show(x: number) {
      offset = x;
      const pages = track();
      if (pages) pages.style.transform = sideways(x);
    }

    /** Moves the track to its end and then does `after`, also when something else begins. */
    async function run(to: number, speed: number, after: () => void) {
      const pages = track();
      if (!pages) return after();
      let done = false;
      const end = () => {
        if (done) return;
        done = true;
        settle = undefined;
        for (const animation of pages.getAnimations()) animation.cancel();
        after();
        show(0);
      };
      settle = end;
      await glide(pages, offset, to, speed);
      end();
    }

    function turn(direction: 1 | -1, speed = 0) {
      settle?.();
      alignPages();
      void run(-direction * element.clientWidth, speed, () => {
        hooks.turn(direction);
        // The new page is in the middle before the track is back, so nothing flickers.
        flushSync();
      });
    }

    interface Pinch {
      kind: "hours" | "days";
      distance: number;
      hour: number;
    }
    let pinch: Pinch | undefined;

    const between = ([a, b]: TouchList) =>
      a && b
        ? {
            x: Math.abs(a.clientX - b.clientX),
            y: Math.abs(a.clientY - b.clientY),
            distance: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY),
            middle: {
              x: (a.clientX + b.clientX) / 2,
              y: (a.clientY + b.clientY) / 2,
            },
          }
        : undefined;

    /** The time under `y` stays there. */
    function setHour(height: number, y: number) {
      const hours = grid();
      const head = hours?.querySelector<HTMLElement>(".head")?.offsetHeight;
      if (!hours || head === undefined) return;
      const old = parseFloat(hours.style.getPropertyValue("--hour"));
      const next = fittingHour(height, hours.clientHeight - head);
      const place = y - hours.getBoundingClientRect().top - head;
      const top = ((hours.scrollTop + place) / old) * next - place;
      hours.style.setProperty("--hour", `${next}px`);
      hours.scrollTop = top;
      shownHour = next;
    }
    let shownHour: number | undefined;

    function keepHour() {
      if (shownHour !== undefined) hooks.setHour(shownHour);
      shownHour = undefined;
    }

    function step(direction: 1 | -1, at: { x: number; y: number }) {
      const under = document.elementFromPoint(at.x, at.y);
      const day = under?.closest<HTMLElement>("[data-day]")?.dataset.day;
      if (!hooks.step(direction, day)) return;
      navigator.vibrate?.(12);
      if (isCalm()) return;
      track()?.animate(
        [
          { opacity: 0, transform: `scale(${direction > 0 ? 0.9 : 1.1})` },
          { opacity: 1, transform: "none" },
        ],
        { duration: 260, easing: "cubic-bezier(0.2, 0, 0, 1)" },
      );
    }

    const followed = new Set<EventTarget>();

    /** The fingers belong to what they touched, also when another view has replaced it. */
    function follow(target: EventTarget | null) {
      if (!target || followed.has(target)) return;
      followed.add(target);
      target.addEventListener("touchmove", touchmove as EventListener, {
        passive: false,
      });
      target.addEventListener("touchend", touchend as EventListener);
      target.addEventListener("touchcancel", touchend as EventListener);
    }

    function unfollow() {
      for (const target of followed) {
        target.removeEventListener("touchmove", touchmove as EventListener);
        target.removeEventListener("touchend", touchend as EventListener);
        target.removeEventListener("touchcancel", touchend as EventListener);
      }
      followed.clear();
    }

    function touchstart(event: TouchEvent) {
      settle?.();
      follow(event.target);
      const touch = event.touches[0];
      if (event.touches.length === 1 && touch) {
        start = { x: touch.clientX, y: touch.clientY, id: touch.identifier };
        isSideways = false;
        trail = new Trail();
        return;
      }
      start = undefined;
      if (isSideways) void run(0, 0, () => undefined);
      isSideways = false;
      const fingers = between(event.touches);
      if (!fingers || event.touches.length !== 2) return;
      // Otherwise the page would scroll with two fingers.
      if (event.cancelable) event.preventDefault();
      const isUpright = fingers.y >= fingers.x * 0.7;
      pinch = {
        kind: grid() && isUpright ? "hours" : "days",
        distance: fingers.distance,
        hour: hooks.hour(),
      };
    }

    function touchmove(event: TouchEvent) {
      if (pinch) {
        const fingers = between(event.touches);
        if (!fingers) return;
        if (event.cancelable) event.preventDefault();
        const scale = fingers.distance / Math.max(40, pinch.distance);
        if (pinch.kind === "hours")
          setHour(pinch.hour * scale, fingers.middle.y);
        else if (scale > STEP || scale < 1 / STEP) {
          pinch.distance = fingers.distance;
          step(scale > 1 ? 1 : -1, fingers.middle);
        }
        return;
      }
      const touch = [...event.touches].find(
        (one) => one.identifier === start?.id,
      );
      if (!start || !touch) return;
      const x = touch.clientX - start.x;
      const y = touch.clientY - start.y;
      if (!isSideways) {
        if (Math.hypot(x, y) < SLOP) return;
        if (Math.abs(x) <= Math.abs(y) || !track()) {
          start = undefined;
          return;
        }
        isSideways = true;
        // Without a jump, however far the finger is already.
        start.x = touch.clientX;
        alignPages();
      }
      if (event.cancelable) event.preventDefault();
      const way = touch.clientX - start.x;
      trail.add(way, event.timeStamp);
      show(way);
    }

    function touchend(event: TouchEvent) {
      if (pinch) {
        if (event.touches.length < 2) {
          pinch = undefined;
          keepHour();
        }
        if (event.touches.length === 0) unfollow();
        return;
      }
      const was = isSideways;
      if (event.touches.length === 0) unfollow();
      start = undefined;
      isSideways = false;
      if (!was) return;
      const speed =
        event.type === "touchend" ? trail.speed(event.timeStamp) : 0;
      if (
        event.type === "touchend" &&
        isTurned(offset, speed, element.clientWidth)
      )
        turn(offset < 0 ? 1 : -1, speed);
      else void run(0, speed, () => undefined);
    }

    let way = 0;
    let resting = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let hourTimer: ReturnType<typeof setTimeout> | undefined;

    /** Two fingers on a trackpad. */
    function zoom(factor: number, y: number) {
      setHour((shownHour ?? hooks.hour()) * factor, y);
      clearTimeout(hourTimer);
      hourTimer = setTimeout(keepHour, 150);
    }

    function wheel(event: WheelEvent) {
      if (event.ctrlKey) {
        event.preventDefault();
        zoom(Math.exp(-event.deltaY / 100), event.clientY);
        return;
      }
      if (Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
      clearTimeout(timer);
      timer = setTimeout(() => {
        way = 0;
        resting = false;
      }, WHEEL_REST);
      if (resting || !track()) return;
      way += event.deltaX;
      if (Math.abs(way) < WHEEL) return;
      resting = true;
      turn(way > 0 ? 1 : -1);
    }

    // Safari's engine has events of its own for the trackpad.
    let gestureScale = 1;
    type Gesture = Event & { scale: number; clientY: number };
    function gesturestart(event: Event) {
      event.preventDefault();
      gestureScale = 1;
    }
    function gesturechange(event: Event) {
      event.preventDefault();
      const { scale, clientY } = event as Gesture;
      zoom(scale / gestureScale, clientY);
      gestureScale = scale;
    }

    const listeners = {
      touchstart,
      wheel,
      gesturestart,
      gesturechange,
    };
    for (const [name, listener] of Object.entries(listeners))
      element.addEventListener(name, listener as EventListener, {
        passive: false,
      });
    const own = (direction: 1 | -1) =>
      track() ? turn(direction) : hooks.turn(direction);
    turnShown = own;
    return () => {
      if (turnShown === own) turnShown = undefined;
      clearTimeout(timer);
      clearTimeout(hourTimer);
      unfollow();
      for (const [name, listener] of Object.entries(listeners))
        element.removeEventListener(name, listener as EventListener);
    };
  };
}
