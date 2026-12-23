import { fromIso, startOfDay } from "../lib/dates";
import { t } from "../lib/i18n";

/** "1990-05-01", or "05-01, year unknown". */
export const birthdayText = (birthday: string) =>
  birthday.startsWith("--")
    ? t("contacts.noYear", { day: birthday.slice(2) })
    : birthday;

/** Days until the next birthday, and the age that it brings if the year is known. */
export function nextBirthday(birthday: string, now = new Date()) {
  const today = startOfDay(now);
  const day = birthday.slice(-5);
  const on = (year: number) => fromIso(`${year}-${day}`);
  const year = today.getFullYear() + (on(today.getFullYear()) < today ? 1 : 0);
  const born = birthday.startsWith("--")
    ? undefined
    : Number(birthday.slice(0, 4));
  return {
    // Days can have 23 or 25 hours.
    days: Math.round((on(year).getTime() - today.getTime()) / 86_400_000),
    age: born && year > born ? year - born : undefined,
  };
}

export function birthdayHint(birthday: string): string {
  const { days, age } = nextBirthday(birthday);
  const when =
    days === 0
      ? t("contacts.birthdayToday")
      : days === 1
        ? t("contacts.birthdayTomorrow")
        : t("contacts.birthdayIn", { count: days });
  return age === undefined ? when : `${when} · ${t("contacts.turns", { age })}`;
}
