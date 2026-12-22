import { t } from "../lib/i18n";

/** Names of details that every server knows. Others are words of the user. */
export const LABELS = [
  "home",
  "work",
  "mobile",
  "main",
  "fax",
  "pager",
  "other",
] as const;

export function labelName(label: string) {
  const known = LABELS.find((item) => item === label);
  return known ? t(`label.${known}`) : label;
}
