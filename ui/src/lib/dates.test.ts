import { describe, expect, it } from "vitest";
import {
  addDays,
  addMonths,
  atMinutes,
  firstDayOfWeek,
  fromIso,
  minutesOfDay,
  monthDays,
  parseClock,
  parseDay,
  startOfWeek,
  toIso,
} from "./dates";

describe("dates", () => {
  it("keeps the clock time across a clock change", () => {
    // Runs in the zone of the machine; the rule must hold for every day of a year.
    for (
      let day = fromIso("2026-01-01");
      day.getFullYear() === 2026;
      day = addDays(day, 1)
    ) {
      expect(day.getHours()).toBe(0);
      expect(minutesOfDay(atMinutes(day, 9 * 60))).toBe(9 * 60);
    }
  });

  it("stays inside the month when moving by months", () => {
    expect(toIso(addMonths(fromIso("2026-01-31"), 1))).toBe("2026-02-28");
    expect(toIso(addMonths(fromIso("2026-01-15"), -1))).toBe("2025-12-15");
  });

  it("follows the first day of the week", () => {
    expect(firstDayOfWeek("en-US")).toBe(0);
    expect(firstDayOfWeek("ru-RU")).toBe(1);
    const thursday = fromIso("2026-12-24");
    expect(toIso(startOfWeek(thursday, 1))).toBe("2026-12-21");
    expect(toIso(startOfWeek(thursday, 0))).toBe("2026-12-20");
  });

  it("fills a month view with six weeks", () => {
    const all = monthDays(fromIso("2026-02-10"), 0);
    expect(all).toHaveLength(42);
    expect(toIso(all[0] as Date)).toBe("2026-02-01");
  });
});

it("reads typed days", () => {
  for (const text of ["2026-05-01", "20260501", "2026.5.1", " 2026/5/01 "])
    expect(parseDay(text)).toBe("2026-05-01");
  for (const text of ["", "2026-04-31", "2026-13-01", "01-05-2026", "soon"])
    expect(parseDay(text)).toBeUndefined();
});

it("reads typed times", () => {
  for (const text of [
    "18:30",
    "1830",
    "18.30",
    "6:30 PM",
    "6:30\u202fPM",
    "630pm",
  ])
    expect(parseClock(text)).toBe("18:30");
  expect(parseClock("9")).toBe("09:00");
  expect(parseClock("12 am")).toBe("00:00");
  expect(parseClock("12 pm")).toBe("12:00");
  for (const text of ["", "24:00", "9:60", "13 pm", "noon"])
    expect(parseClock(text)).toBeUndefined();
});
