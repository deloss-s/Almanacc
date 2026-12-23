import { expect, test } from "vitest";
import { clockText } from "../lib/i18n";
import { dayBefore, presets, reminderText, tidy } from "./reminders";

test("a reminder is told in the largest unit that fits", () => {
  const text = (minutes: number) => reminderText(minutes, false, "09:00");
  expect([0, 10, 60, 90, 120, 1440, 20160].map(text)).toEqual([
    "At the start",
    "10 minutes before",
    "1 hour before",
    "90 minutes before",
    "2 hours before",
    "1 day before",
    "2 weeks before",
  ]);
});

test("a whole day is reminded of at a time of day", () => {
  const text = (minutes: number) => reminderText(minutes, true, "08:30");
  expect(text(0)).toBe(`On the day, ${clockText("08:30")}`);
  expect(text(10)).toBe(text(0));
  expect(text(900)).toBe(`The day before, ${clockText("09:00")}`);
  expect(text(dayBefore(2, "18:15"))).toBe(
    `2 days before, ${clockText("18:15")}`,
  );
  expect(text(1440)).toBe(`The day before, ${clockText("00:00")}`);
  expect(presets(true, "09:00")).toEqual([0, 900, 2340, 9540]);
});

test("the same reminder is there only once", () => {
  expect(tidy([60, 5, 60, 10])).toEqual([5, 10, 60]);
});
