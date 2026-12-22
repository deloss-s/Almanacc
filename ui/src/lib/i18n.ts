import en from "../locales/en.json";
import { addDays, sameDay, startOfDay } from "./dates";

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

/** Dates and times in the system locale. */
export const formats = {
  time: format({ hour: "numeric", minute: "2-digit" }),
  hour: format({ hour: "numeric" }),
  day: format({ day: "numeric", month: "short" }),
  dayWithYear: format({ day: "numeric", month: "short", year: "numeric" }),
  fullDay: format({ weekday: "long", day: "numeric", month: "long" }),
  dayAndTime: format({
    day: "numeric",
    month: "short",
    hour: "numeric",
    minute: "2-digit",
  }),
  full: format({ dateStyle: "medium", timeStyle: "short" }),
  month: format({ month: "long", year: "numeric" }),
  weekday: format({ weekday: "short" }),
  weekdayNarrow: format({ weekday: "narrow" }),
};

/** Formats a time for a list: the time for today, otherwise the date. */
export function formatDate(date: Date, now = new Date()): string {
  if (sameDay(date, now)) return formats.time(date);
  return date.getFullYear() === now.getFullYear()
    ? formats.day(date)
    : formats.dayWithYear(date);
}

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
