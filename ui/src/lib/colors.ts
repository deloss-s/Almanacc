/** Colors to choose from, dark enough for white text and marks. */
export const COLORS = [
  "#0b57d0",
  "#0288d1",
  "#00796b",
  "#188038",
  "#689f38",
  "#b58900",
  "#e37400",
  "#d84315",
  "#b3261e",
  "#c2185b",
  "#8430ce",
  "#5e35b1",
  "#3949ab",
  "#795548",
  "#546e7a",
];

/** White or black, whichever is easier to read on a color. White wins when both are fine. */
export function textOn(color: string): string {
  const value = parseInt(color.slice(1), 16);
  const [red, green, blue] = [value >> 16, value >> 8, value].map((part) => {
    const share = (part & 255) / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  const luminance = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  return 1.05 / (luminance + 0.05) >= 3 ? "#ffffff" : "#1f1f1f";
}

/** Hue in degrees, the others in percent. */
export interface Hsv {
  hue: number;
  saturation: number;
  brightness: number;
}

/** Reads `#rrggbb` and `#rgb`, with or without the `#`. */
export function parseColor(text: string): string | undefined {
  const digits = text.trim().replace(/^#/, "").toLowerCase();
  if (/^[0-9a-f]{6}$/.test(digits)) return `#${digits}`;
  if (/^[0-9a-f]{3}$/.test(digits))
    return `#${[...digits].map((digit) => digit + digit).join("")}`;
  return undefined;
}

export function toHsv(color: string): Hsv {
  const value = parseInt(color.slice(1), 16);
  const red = ((value >> 16) & 255) / 255;
  const green = ((value >> 8) & 255) / 255;
  const blue = (value & 255) / 255;
  const most = Math.max(red, green, blue);
  const range = most - Math.min(red, green, blue);
  let sector = 0;
  if (range > 0) {
    if (most === red) sector = ((green - blue) / range + 6) % 6;
    else if (most === green) sector = (blue - red) / range + 2;
    else sector = (red - green) / range + 4;
  }
  return {
    hue: sector * 60,
    saturation: most === 0 ? 0 : (range / most) * 100,
    brightness: most * 100,
  };
}

export function fromHsv({ hue, saturation, brightness }: Hsv): string {
  const most = brightness / 100;
  const part = (offset: number) => {
    const sector = (offset + hue / 60) % 6;
    const share = Math.max(0, Math.min(sector, 4 - sector, 1));
    const value = most - most * (saturation / 100) * share;
    return Math.round(value * 255)
      .toString(16)
      .padStart(2, "0");
  };
  return `#${part(5)}${part(3)}${part(1)}`;
}
