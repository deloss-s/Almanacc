/** How an event repeats. The app keeps the value of an `RRULE`, and the form edits a `Repeat`. */
import { addDays, addMonths, dayOfWeek, fromIso, toIso } from "../lib/dates";
import { formats, t, type MessageKey } from "../lib/i18n";

export type Unit = "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY";

export interface Repeat {
  unit: Unit;
  interval: number;
  /** Days of the week, 0 for Sunday. Only for weeks. */
  weekdays: number[];
  /** On the same date of a month, or on the same weekday, counted from the beginning or the end. */
  monthly: "date" | "weekday" | "lastWeekday";
  /** The last day. */
  until: string | null;
  count: number | null;
}

const DAYS = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
const WORKDAYS = [1, 2, 3, 4, 5];

const daily: Repeat = {
  unit: "DAILY",
  interval: 1,
  weekdays: [],
  monthly: "date",
  until: null,
  count: null,
};

/** Which of its kind in the month a day is: the first Friday, the second… */
const place = (day: Date) => Math.ceil(day.getDate() / 7);
const isLast = (day: Date) => addDays(day, 7).getMonth() !== day.getMonth();

export const sortDays = (weekdays: number[]) =>
  weekdays.sort((a, b) => dayOfWeek(a) - dayOfWeek(b));

const same = (a: number[], b: number[]) => a.join() === b.join();

/** The rule for a series that has a date on `day`. */
export function writeRule(repeat: Repeat, day: Date): string {
  const parts = [`FREQ=${repeat.unit}`];
  if (repeat.interval > 1) parts.push(`INTERVAL=${repeat.interval}`);
  if (repeat.unit === "WEEKLY") {
    const days = repeat.weekdays.length > 0 ? repeat.weekdays : [day.getDay()];
    parts.push(`BYDAY=${days.map((one) => DAYS[one]).join(",")}`);
  }
  if (repeat.unit === "MONTHLY") {
    const name = DAYS[day.getDay()] ?? "";
    if (repeat.monthly === "date") parts.push(`BYMONTHDAY=${day.getDate()}`);
    if (repeat.monthly === "weekday") parts.push(`BYDAY=${place(day)}${name}`);
    if (repeat.monthly === "lastWeekday") parts.push(`BYDAY=-1${name}`);
  }
  if (repeat.until) parts.push(`UNTIL=${repeat.until.replaceAll("-", "")}`);
  else if (repeat.count) parts.push(`COUNT=${repeat.count}`);
  return parts.join(";");
}

/** The last day of a rule, on the clock of this device. */
function lastDay(text: string): string | null {
  const [, year, month, day, time] =
    /^(\d{4})(\d\d)(\d\d)(?:T(\d{6})Z?)?$/.exec(text) ?? [];
  if (!year || !month || !day) return null;
  const iso = `${year}-${month}-${day}`;
  if (!time || !text.endsWith("Z")) return iso;
  const clock = time.replace(/(\d\d)(\d\d)(\d\d)/, "$1:$2:$3");
  return toIso(new Date(`${iso}T${clock}Z`));
}

/** `undefined` for rules that the form cannot show. They stay as they are. `day` is one of the dates. */
export function readRule(rule: string, day: Date): Repeat | undefined {
  const repeat = { ...daily, weekdays: [day.getDay()] };
  let days: string[] = [];
  for (const part of rule.split(";")) {
    const [name = "", value = ""] = part.split("=");
    switch (name.toUpperCase()) {
      case "FREQ":
        if (!["DAILY", "WEEKLY", "MONTHLY", "YEARLY"].includes(value))
          return undefined;
        repeat.unit = value as Unit;
        break;
      case "INTERVAL":
        repeat.interval = Number(value);
        break;
      case "COUNT":
        repeat.count = Number(value);
        break;
      case "UNTIL":
        repeat.until = lastDay(value);
        if (!repeat.until) return undefined;
        break;
      case "BYDAY":
        days = value.split(",");
        break;
      case "BYMONTHDAY":
        if (Number(value) !== day.getDate()) return undefined;
        break;
      case "BYMONTH":
        if (Number(value) !== day.getMonth() + 1) return undefined;
        break;
      case "WKST":
        break;
      default:
        return undefined;
    }
  }
  if (!/FREQ=/i.test(rule) || !(repeat.interval >= 1)) return undefined;
  if (days.length === 0) return repeat;
  const plain = days.map((one) => DAYS.indexOf(one));
  if (repeat.unit === "WEEKLY" && !plain.includes(-1)) {
    repeat.weekdays = sortDays(plain);
    return repeat;
  }
  const [, number, name = ""] = /^(-?\d)(\w\w)$/.exec(days.join()) ?? [];
  if (repeat.unit !== "MONTHLY" || DAYS.indexOf(name) !== day.getDay())
    return undefined;
  if (number === "-1" && isLast(day)) repeat.monthly = "lastWeekday";
  else if (Number(number) === place(day)) repeat.monthly = "weekday";
  else return undefined;
  return repeat;
}

/** The rule after the date on `from` has moved to `to`: Tuesdays become Wednesdays. */
export function followRule(rule: string, from: Date, to: Date): string {
  if (toIso(from) === toIso(to)) return rule;
  const repeat = readRule(rule, from);
  if (!repeat) return rule;
  const turn = (to.getDay() - from.getDay() + 7) % 7;
  repeat.weekdays = sortDays(repeat.weekdays.map((day) => (day + turn) % 7));
  if (repeat.monthly === "lastWeekday" && !isLast(to))
    repeat.monthly = "weekday";
  if (repeat.monthly === "weekday" && place(to) === 5)
    repeat.monthly = "lastWeekday";
  // The end is written with more detail than the form knows.
  const end = /;?(UNTIL=[^;]*)/i.exec(rule)?.[1];
  const text = writeRule({ ...repeat, until: null }, to);
  return end ? `${text};${end}` : text;
}

/** What the menu offers for an event on `day`. */
export function presets(day: Date): string[] {
  const rule = (changes: Partial<Repeat>) =>
    writeRule({ ...daily, weekdays: [day.getDay()], ...changes }, day);
  return [
    rule({}),
    rule({ unit: "WEEKLY" }),
    // There is not always a fifth one.
    ...(place(day) < 5 ? [rule({ unit: "MONTHLY", monthly: "weekday" })] : []),
    ...(isLast(day) ? [rule({ unit: "MONTHLY", monthly: "lastWeekday" })] : []),
    rule({ unit: "MONTHLY" }),
    rule({ unit: "YEARLY" }),
    rule({ unit: "WEEKLY", weekdays: WORKDAYS }),
  ];
}

/** What the form for an own rule begins with. */
export function ownRepeat(rule: string, day: Date): Repeat {
  const known = rule ? readRule(rule, day) : undefined;
  return known ?? { ...daily, unit: "WEEKLY", weekdays: [day.getDay()] };
}

/** The day that the form suggests as the last one. */
export const suggestedEnd = (unit: Unit, day: Date) =>
  toIso(
    unit === "DAILY"
      ? addMonths(day, 1)
      : addMonths(day, unit === "YEARLY" ? 60 : unit === "WEEKLY" ? 3 : 12),
  );

const UNITS: Record<Unit, [MessageKey, MessageKey]> = {
  DAILY: ["repeat.daily", "repeat.everyDays"],
  WEEKLY: ["repeat.weekly", "repeat.everyWeeks"],
  MONTHLY: ["repeat.monthly", "repeat.everyMonths"],
  YEARLY: ["repeat.yearly", "repeat.everyYears"],
};

/** "on the second Friday" */
export function monthlyText(monthly: Repeat["monthly"], day: Date): string {
  const weekday = formats.weekdayLong(day);
  if (monthly === "date") return t("repeat.onDate", { day: day.getDate() });
  if (monthly === "lastWeekday") return t("repeat.onLast", { weekday });
  const keys: MessageKey[] = [
    "repeat.onFirst",
    "repeat.onSecond",
    "repeat.onThird",
    "repeat.onFourth",
  ];
  return t(keys[place(day) - 1] ?? "repeat.onLast", { weekday });
}

/** "Every 2 weeks on Mon, Thu, 10 times" */
export function ruleText(rule: string, day: Date): string {
  const repeat = readRule(rule, day);
  if (!repeat) return t("repeat.other");
  const { unit, interval, weekdays, until, count } = repeat;
  const [one, many] = UNITS[unit];
  let text = t(interval === 1 ? one : many, { count: interval });
  if (unit === "WEEKLY") {
    // 4 January 2026 was a Sunday.
    const names = weekdays.map((one) => addDays(new Date(2026, 0, 4), one));
    if (same(weekdays, WORKDAYS))
      text =
        interval === 1
          ? t("repeat.workdays")
          : `${text} ${t("repeat.onWorkdays")}`;
    else
      text += ` ${t("repeat.on", {
        days: names
          .map(names.length === 1 ? formats.weekdayLong : formats.weekday)
          .join(", "),
      })}`;
  }
  if (unit === "MONTHLY") text += ` ${monthlyText(repeat.monthly, day)}`;
  if (unit === "YEARLY")
    text += ` ${t("repeat.on", { days: formats.dayOfYear(day) })}`;
  if (until)
    return `${text}, ${t("repeat.until", { day: formats.day(fromIso(until)) })}`;
  if (count)
    return `${text}, ${t(count === 1 ? "repeat.once" : "repeat.times", { count })}`;
  return text;
}
