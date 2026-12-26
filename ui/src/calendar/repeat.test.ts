import { expect, test } from "vitest";
import {
  followRule,
  ownRepeat,
  presets,
  readRule,
  ruleText,
  writeRule,
} from "./repeat";

// A Friday, the last one of its month and the fourth.
const day = new Date(2026, 11, 25);

test("the menu offers what fits the day", () => {
  expect(presets(day)).toEqual([
    "FREQ=DAILY",
    "FREQ=WEEKLY;BYDAY=FR",
    "FREQ=MONTHLY;BYDAY=4FR",
    "FREQ=MONTHLY;BYDAY=-1FR",
    "FREQ=MONTHLY;BYMONTHDAY=25",
    "FREQ=YEARLY",
    "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
  ]);
  expect(presets(new Date(2026, 11, 31)).join()).not.toContain("5TH");
});

test("rules survive the form", () => {
  for (const rule of [
    ...presets(day),
    "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR;COUNT=10",
    "FREQ=DAILY;INTERVAL=3;UNTIL=20270101",
  ]) {
    const repeat = readRule(rule, day);
    expect(repeat && writeRule(repeat, day)).toBe(rule);
  }
  for (const rule of [
    "",
    "FREQ=HOURLY",
    "FREQ=MONTHLY;BYDAY=1MO",
    "FREQ=MONTHLY;BYMONTHDAY=1,15",
    "FREQ=WEEKLY;BYSETPOS=1",
  ])
    expect(readRule(rule, day)).toBeUndefined();
  expect(ownRepeat("", day)).toMatchObject({ unit: "WEEKLY", weekdays: [5] });
});

test("a rule is told in words", () => {
  const text = (rule: string) => ruleText(rule, day);
  expect(text("FREQ=DAILY")).toBe("Daily");
  expect(text("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR")).toBe(
    "Every weekday (Monday to Friday)",
  );
  expect(text("FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=25;COUNT=3")).toBe(
    "Every 2 months on day 25, 3 times",
  );
  expect(text("FREQ=DAILY;UNTIL=20270101")).toBe("Daily, until 2027-01-01");
  expect(text("FREQ=HOURLY")).toBe("Repeats by an own rule");
});

test("a rule follows the day of its event", () => {
  const next = new Date(2026, 11, 26);
  const follow = (rule: string) => followRule(rule, day, next);
  expect(follow("FREQ=WEEKLY;BYDAY=FR")).toBe("FREQ=WEEKLY;BYDAY=SA");
  expect(follow("FREQ=WEEKLY;BYDAY=FR,SA;COUNT=4")).toBe(
    "FREQ=WEEKLY;BYDAY=SU,SA;COUNT=4",
  );
  expect(follow("FREQ=MONTHLY;BYMONTHDAY=25;UNTIL=20270301T205959Z")).toBe(
    "FREQ=MONTHLY;BYMONTHDAY=26;UNTIL=20270301T205959Z",
  );
  expect(follow("FREQ=MONTHLY;BYDAY=4FR")).toBe("FREQ=MONTHLY;BYDAY=4SA");
  expect(follow("FREQ=HOURLY")).toBe("FREQ=HOURLY");
  expect(followRule("FREQ=WEEKLY", day, day)).toBe("FREQ=WEEKLY");
});
