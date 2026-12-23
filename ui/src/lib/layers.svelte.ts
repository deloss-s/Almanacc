/**
 * What the Android app shares with the page: the Back button, two fingers and the space that
 * system bars take. MainActivity.kt calls the functions on `window`.
 */

declare global {
  interface Window {
    almanaccBack?: () => boolean;
    almanaccInsets?: (top: number, bottom: number) => boolean;
    /** Shows what was tapped in a widget. */
    almanaccOpen?: (target: string) => boolean;
    almanaccPinch?: (factor: number) => void;
    /** Set by the Android app. */
    almanaccAndroid?: {
      setDark(dark: boolean): void;
      /** Two fingers enlarge a message only while one is open. */
      setReading(reading: boolean): void;
    };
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

/** How much the open message is enlarged. Its frame has no scripts and cannot tell the page. */
export const pinch = $state({ scale: 1 });

window.almanaccPinch = (factor) => {
  const scale = Math.min(4, Math.max(0.5, pinch.scale * factor));
  pinch.scale = scale;
};

/** Call it in a component. While `open` is true, Back calls `close`. */
export function backCloses(open: () => boolean, close: () => void) {
  const isOpen = $derived(open());
  $effect(() => {
    if (!isOpen) return;
    const layer = { close };
    layers.push(layer);
    return () => {
      layers.splice(layers.indexOf(layer), 1);
    };
  });
}
