import en from "../locales/en.json";
import { addDays, fromClock, sameDay, startOfDay, toIso } from "./dates";

export type MessageKey = keyof typeof en;

/** Returns a UI string and fills in its `{placeholders}`. */
export function t(
  key: MessageKey,
  values: Record<string, string | number> = {},
): string {
  return en[key].replace(/\{(\w+)\}/g, (placeholder, name: string) =>
    String(values[name] ?? placeholder),
  );
}

const format = (options: Intl.DateTimeFormatOptions) => {
  const formatter = new Intl.DateTimeFormat(undefined, options);
  return (date: Date) => formatter.format(date);
};

const time = format({ hour: "numeric", minute: "2-digit" });
const weekday = format({ weekday: "short" });

/** Days are always YYYY-MM-DD. Times and names follow the system locale. */
export const formats = {
  time,
  hour: format({ hour: "numeric" }),
  day: toIso,
  fullDay: (date: Date) => `${weekday(date)}, ${toIso(date)}`,
  full: (date: Date) => `${toIso(date)} ${time(date)}`,
  month: format({ month: "long", year: "numeric" }),
  weekday,
  weekdayLong: format({ weekday: "long" }),
  dayOfYear: format({ day: "numeric", month: "long" }),
  weekdayNarrow: format({ weekday: "narrow" }),
};

/** `HH:MM` as the system writes times. */
export const clockText = (clock: string) => time(fromClock(new Date(), clock));

/** Formats a time for a list: the time for today, otherwise the date. */
export const formatDate = (date: Date, now = new Date()) =>
  sameDay(date, now) ? time(date) : toIso(date);

/** Header for a group of messages. */
export function dateGroup(date: Date, now = new Date()): string {
  const today = startOfDay(now);
  if (date >= today) return t("date.today");
  if (date >= addDays(today, -1)) return t("date.yesterday");
  if (date >= addDays(today, -7)) return t("date.week");
  return formats.month(date);
}

export function formatSize(bytes: number): string {
  const units = ["B", "KB", "MB", "GB"];
  let size = bytes;
  let unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit += 1;
  }
  return `${size.toLocaleString(undefined, { maximumFractionDigits: size < 10 ? 1 : 0 })} ${units[unit]}`;
}
