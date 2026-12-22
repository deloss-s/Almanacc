import { expect, test } from "vitest";
import { isFar } from "./swipe";

test("a swipe acts when it is long, or shorter and quick", () => {
  expect(isFar(120, 0, 500)).toBe(true);
  expect(isFar(-120, 0, 500)).toBe(true);
  expect(isFar(80, 0, 500)).toBe(false);
  // A narrow list needs less.
  expect(isFar(80, 0, 300)).toBe(true);
  expect(isFar(-50, -0.8, 500)).toBe(true);
  expect(isFar(20, 2, 500)).toBe(false);
});

test("a finger on its way back does not act", () => {
  expect(isFar(130, -0.8, 500)).toBe(false);
  expect(isFar(-60, 0.8, 500)).toBe(false);
});
