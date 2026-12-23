/** Date helpers. Days are local `Date`s at midnight; ISO dates are `YYYY-MM-DD` in local time. */

export const MINUTES_PER_DAY = 24 * 60;

export const startOfDay = (date: Date) =>
  new Date(date.getFullYear(), date.getMonth(), date.getDate());

export const addDays = (date: Date, days: number) =>
  new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);

export const startOfMonth = (date: Date) =>
  new Date(date.getFullYear(), date.getMonth(), 1);

/** Moves by whole months and stays inside the target month: 31 January becomes 28 February. */
export function addMonths(date: Date, months: number): Date {
  const last = new Date(date.getFullYear(), date.getMonth() + months + 1, 0);
  return new Date(
    last.getFullYear(),
    last.getMonth(),
    Math.min(date.getDate(), last.getDate()),
  );
}

export const sameDay = (a: Date, b: Date) =>
  a.toDateString() === b.toDateString();

/** Time on a day by the clock, so that 9:00 stays 9:00 when the clocks change. */
export const atMinutes = (day: Date, minutes: number) =>
  new Date(day.getFullYear(), day.getMonth(), day.getDate(), 0, minutes);

export const minutesOfDay = (date: Date) =>
  date.getHours() * 60 + date.getMinutes();

export function toIso(date: Date): string {
  const part = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${part(date.getMonth() + 1)}-${part(date.getDate())}`;
}

export function fromIso(iso: string): Date {
  const [year = 1970, month = 1, day = 1] = iso.split("-").map(Number);
  return new Date(year, month - 1, day);
}

/** `HH:MM`. */
export function toClock(date: Date): string {
  const part = (value: number) => String(value).padStart(2, "0");
  return `${part(date.getHours())}:${part(date.getMinutes())}`;
}

export function fromClock(day: Date, clock: string): Date {
  const [hours = 0, minutes = 0] = clock.split(":").map(Number);
  return atMinutes(day, hours * 60 + minutes);
}

/** Reads a day that somebody has typed: 2026-05-01, 20260501, 2026.5.1. */
export function parseDay(text: string): string | undefined {
  const [, year, month, day] =
    /^(\d{4})[-./ ]?(\d{1,2})[-./ ]?(\d{1,2})$/.exec(text.trim()) ?? [];
  if (!year || !month || !day) return undefined;
  const iso = `${year}-${month.padStart(2, "0")}-${day.padStart(2, "0")}`;
  // 31 April would become 1 May.
  return toIso(fromIso(iso)) === iso ? iso : undefined;
}

/** Reads a time that somebody has typed: 18:30, 1830, 9, 6:30 pm. */
export function parseClock(text: string): string | undefined {
  const [, hour, minute = "0", half] =
    /^(\d{1,2})(?:[:. ]?(\d{2}))?\s*(?:([ap])\.?m?\.?)?$/i.exec(text.trim()) ??
    [];
  if (!hour) return undefined;
  let hours = Number(hour);
  if (half) {
    if (hours < 1 || hours > 12) return undefined;
    hours = (hours % 12) + (half.toLowerCase() === "p" ? 12 : 0);
  }
  const minutes = Number(minute);
  if (hours > 23 || minutes > 59) return undefined;
  return `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}`;
}

export const toSeconds = (date: Date) => Math.floor(date.getTime() / 1000);
export const fromSeconds = (seconds: number) => new Date(seconds * 1000);

type LocaleWithWeek = Intl.Locale & {
  getWeekInfo?: () => { firstDay: number };
  weekInfo?: { firstDay: number };
};

/** First day of the week in the system locale, 0 for Sunday. */
export function firstDayOfWeek(locale = navigator.language): number {
  const info = new Intl.Locale(locale) as LocaleWithWeek;
  return ((info.getWeekInfo?.() ?? info.weekInfo)?.firstDay ?? 1) % 7;
}

export const startOfWeek = (date: Date, firstDay: number) =>
  addDays(date, -((date.getDay() - firstDay + 7) % 7));

export const days = (start: Date, count: number) =>
  Array.from({ length: count }, (_, index) => addDays(start, index));

/** The weeks that a month view shows, as days. Always six, so that the height never jumps. */
export const monthDays = (date: Date, firstDay: number) =>
  days(startOfWeek(startOfMonth(date), firstDay), 42);
