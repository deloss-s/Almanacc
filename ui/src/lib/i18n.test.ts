import { describe, expect, it } from "vitest";
import { dateGroup, formatDate, formatSize, t } from "./i18n";

const now = new Date(2026, 5, 15, 12);

describe("t", () => {
  it("fills in values and keeps unknown placeholders visible", () => {
    expect(t("message.blocked", { count: 3 })).toBe("Remote images blocked: 3");
    expect(t("message.blocked")).toBe("Remote images blocked: {count}");
  });
});

describe("dates in lists", () => {
  it("shows the time only for today and the year only for other years", () => {
    expect(formatDate(new Date(2026, 5, 15, 9), now)).toMatch(/9/);
    expect(formatDate(new Date(2026, 5, 14, 9), now)).not.toMatch(/2026|:/);
    expect(formatDate(new Date(2025, 5, 14, 9), now)).toMatch(/2025|25/);
  });

  it("groups by today, yesterday, week and month", () => {
    expect(dateGroup(new Date(2026, 5, 15, 0), now)).toBe("Today");
    expect(dateGroup(new Date(2026, 5, 14, 23, 59), now)).toBe("Yesterday");
    expect(dateGroup(new Date(2026, 5, 9), now)).toBe("Last 7 days");
    expect(dateGroup(new Date(2026, 4, 9), now)).toMatch(/2026/);
  });
});

it("formats sizes", () => {
  expect(formatSize(500)).toBe("500 B");
  expect(formatSize(184_320)).toBe("180 KB");
});
