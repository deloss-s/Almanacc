import { expect, test } from "vitest";
import { fittingHour, isTurned } from "./gestures";

test("a page turns when it is pulled far, or quickly", () => {
  expect(isTurned(-200, 0, 400)).toBe(true);
  expect(isTurned(60, 0, 400)).toBe(false);
  expect(isTurned(60, 0.8, 400)).toBe(true);
  // A finger on its way back does not turn it.
  expect(isTurned(200, -0.8, 400)).toBe(false);
  expect(isTurned(5, 2, 400)).toBe(false);
});

test("hours are never lower than a whole day needs", () => {
  expect(fittingHour(5, 720)).toBe(30);
  expect(fittingHour(60, 720)).toBe(60);
  expect(fittingHour(900, 720)).toBe(240);
  // On a large screen the usual height stays possible.
  expect(fittingHour(48, 2400)).toBe(48);
});
