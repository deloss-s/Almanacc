import { t } from "../lib/i18n";

/** "1 May 1990", or "1 May, year unknown". */
export function birthdayText(birthday: string) {
  const isYearless = birthday.startsWith("--");
  // 2000 had a 29 February.
  const day = new Date(
    `${isYearless ? birthday.replace("--", "2000-") : birthday}T12:00`,
  );
  const text = day.toLocaleDateString(undefined, {
    day: "numeric",
    month: "long",
    year: isYearless ? undefined : "numeric",
  });
  return isYearless ? t("contacts.noYear", { day: text }) : text;
}
