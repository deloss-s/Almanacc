import type { Account } from "./api";
import type { MessageKey } from "./i18n";

export type Service = "mail" | "calendar";
export type AccountKind = "google" | "icloud" | "outlook" | "imap" | "caldav";

/** In the order in which they are offered. */
export const ACCOUNT_KINDS: {
  id: AccountKind;
  label: MessageKey;
  services: Service[];
  /** Whether such an account can be added already. */
  ready: boolean;
}[] = [
  {
    id: "google",
    label: "account.google",
    services: ["mail", "calendar"],
    ready: true,
  },
  { id: "icloud", label: "account.icloud", services: ["mail"], ready: true },
  {
    id: "outlook",
    label: "account.outlook",
    services: ["mail", "calendar"],
    ready: false,
  },
  { id: "imap", label: "account.imap", services: ["mail"], ready: true },
  {
    id: "caldav",
    label: "account.caldav",
    services: ["calendar"],
    ready: false,
  },
];

/** The services that an account has. Each of them can be switched off. */
export const servicesOf = (account: Account): Service[] =>
  (["mail", "calendar"] as const).filter(
    (service) => account[service] !== null,
  );

export const accountsWith = (accounts: Account[], service: Service) =>
  accounts.filter((account) => account[service] === true);

/** Which sections there is something to show for. */
export function sectionsFor(accounts: Account[], demo: boolean) {
  return {
    mail: accountsWith(accounts, "mail").length > 0,
    calendar: accountsWith(accounts, "calendar").length > 0,
    tasks: demo,
  };
}
