import { expect, test } from "vitest";
import { COLORS, fromHsv, parseColor, textOn, toHsv } from "./colors";

test("colors survive the way to hue, saturation and brightness and back", () => {
  for (const color of [...COLORS, "#000000", "#ffffff", "#808080", "#ff00fe"])
    expect(fromHsv(toHsv(color))).toBe(color);
  expect(fromHsv({ hue: 360, saturation: 100, brightness: 100 })).toBe(
    "#ff0000",
  );
  expect(toHsv("#00ff00")).toEqual({
    hue: 120,
    saturation: 100,
    brightness: 100,
  });
});

test("a typed color may be short and may miss its sign", () => {
  expect(parseColor(" 0B57D0 ")).toBe("#0b57d0");
  expect(parseColor("#f0a")).toBe("#ff00aa");
  expect(parseColor("red")).toBeUndefined();
  expect(parseColor("#12345")).toBeUndefined();
});

test("text on a color can be read", () => {
  for (const color of ["#0b57d0", "#188038", "#b3261e", "#000000"])
    expect(textOn(color)).toBe("#ffffff");
  for (const color of ["#ffffff", "#fdd663", "#c2e7ff"])
    expect(textOn(color)).toBe("#1f1f1f");
});
