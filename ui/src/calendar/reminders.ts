import { toClock } from "../lib/dates";
import { clockText, t } from "../lib/i18n";

const HOUR = 60;
const DAY = 24 * HOUR;
const WEEK = 7 * DAY;

/** Google allows no more, neither in number nor in time. */
export const MOST = 5;
export const LONGEST = 4 * WEEK;

/** 0 minutes before a whole day means its morning. A few more count as 0, like in the core. */
const isMorning = (minutes: number) => minutes <= HOUR;

/** Sorted, and each only once. */
export const tidy = (reminders: number[]) =>
  [...new Set(reminders)].sort((a, b) => a - b);

/** That many days before a whole day, at a time. */
export function dayBefore(days: number, clock: string): number {
  const [hours = 0, minutes = 0] = clock.split(":").map(Number);
  return days * DAY - hours * HOUR - minutes;
}

export const presets = (isDay: boolean, remindAt: string): number[] =>
  isDay
    ? [0, ...[1, 2, 7].map((days) => dayBefore(days, remindAt))]
    : [0, 5, 10, 15, 30, HOUR, 2 * HOUR, DAY];

/** "10 minutes before", or "The day before, 9:00 AM" for a whole day. */
export function reminderText(
  minutes: number,
  isDay: boolean,
  remindAt: string,
): string {
  if (isDay) {
    if (isMorning(minutes))
      return t("reminder.onTheDay", { time: clockText(remindAt) });
    const count = Math.ceil(minutes / DAY);
    const at = count * DAY - minutes;
    const time = clockText(
      toClock(new Date(2026, 0, 1, Math.floor(at / HOUR), at % HOUR)),
    );
    return count === 1
      ? t("reminder.dayBeforeAt", { time })
      : t("reminder.daysBeforeAt", { count, time });
  }
  if (minutes === 0) return t("reminder.atStart");
  const units = [
    [WEEK, "reminder.week", "reminder.weeks"],
    [DAY, "reminder.day", "reminder.days"],
    [HOUR, "reminder.hour", "reminder.hours"],
  ] as const;
  for (const [length, one, many] of units) {
    const count = minutes / length;
    if (Number.isInteger(count)) return t(count === 1 ? one : many, { count });
  }
  return t("reminder.minutes", { count: minutes });
}
