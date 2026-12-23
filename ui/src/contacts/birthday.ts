import { t } from "../lib/i18n";

/** "1990-05-01", or "05-01, year unknown". */
export const birthdayText = (birthday: string) =>
  birthday.startsWith("--")
    ? t("contacts.noYear", { day: birthday.slice(2) })
    : birthday;
