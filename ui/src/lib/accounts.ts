import type { Account } from "./api";
import type { MessageKey } from "./i18n";

export const SERVICES = ["mail", "calendar", "tasks"] as const;
export type Service = (typeof SERVICES)[number];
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
    services: ["mail", "calendar", "tasks"],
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
    services: ["calendar", "tasks"],
    ready: true,
  },
];

/** The services that an account has. Each of them can be switched off. */
export const servicesOf = (account: Account): Service[] =>
  SERVICES.filter((service) => account[service] !== null);

export const accountsWith = (accounts: Account[], service: Service) =>
  accounts.filter((account) => account[service] === true);

/** What an account is called: the name from the user, or its own if no other account has it. */
export const titleOf = (account: Account, accounts: Account[]) =>
  account.label ||
  (accounts.some(
    (other) => other.id !== account.id && other.name === account.name,
  )
    ? account.address
    : account.name);

/** A Google account that was added before the app knew tasks has to sign in again. */
export const lacksTasks = (account: Account) =>
  account.kind === "google" && account.tasks === null;

/** Which sections there is something to show for. */
export function sectionsFor(accounts: Account[]) {
  return {
    mail: accountsWith(accounts, "mail").length > 0,
    calendar: accountsWith(accounts, "calendar").length > 0,
    tasks: accounts.some(
      (account) => account.tasks === true || lacksTasks(account),
    ),
  };
}
