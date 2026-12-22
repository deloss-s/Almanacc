/**
 * What the Android app shares with the page: the Back button and the space that system bars
 * take. MainActivity.kt calls the functions on `window`.
 */

import { app } from "./app.svelte";

declare global {
  interface Window {
    almanaccBack?: () => boolean;
    almanaccInsets?: (top: number, bottom: number) => boolean;
    /** Set by the Android app. */
    almanaccTheme?: { setDark(dark: boolean): void };
  }
}

/** Open screens, drawers and dialogs. Back closes the newest one. */
const layers: { close: () => void }[] = [];

/** Returns false when nothing is open and Back should leave the app. */
window.almanaccBack = () => {
  const layer = layers.at(-1);
  layer?.close();
  return layer !== undefined;
};

window.almanaccInsets = (top, bottom) => {
  const { style } = document.documentElement;
  style.setProperty("--inset-top", `${top}px`);
  style.setProperty("--inset-bottom", `${bottom}px`);
  return true;
};

/** Call it in a component. While `open` is true, Back calls `close`. */
export function backCloses(open: () => boolean, close: () => void) {
  const isOpen = $derived(open());
  $effect(() => {
    if (!app.narrow || !isOpen) return;
    const layer = { close };
    layers.push(layer);
    return () => {
      layers.splice(layers.indexOf(layer), 1);
    };
  });
}
