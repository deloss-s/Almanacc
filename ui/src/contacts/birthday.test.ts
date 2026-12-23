import { expect, test } from "vitest";
import { nextBirthday } from "./birthday";

test("the next birthday is counted from today", () => {
  const now = new Date(2026, 11, 23, 15);
  expect(nextBirthday("1990-12-23", now)).toEqual({ days: 0, age: 36 });
  expect(nextBirthday("1990-12-22", now)).toEqual({ days: 364, age: 37 });
  expect(nextBirthday("--12-24", now)).toEqual({ days: 1, age: undefined });
});
