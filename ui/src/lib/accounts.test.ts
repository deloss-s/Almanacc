import { expect, test } from "vitest";
import {
  ACCOUNT_KINDS,
  accountsWith,
  sectionsFor,
  servicesOf,
  titleOf,
} from "./accounts";
import type { Account } from "./api";

const account = (
  id: number,
  mail: boolean | null,
  calendar: boolean | null,
  tasks: boolean | null = false,
): Account => ({
  id,
  kind: "google",
  name: "Me",
  address: `${id}@example.com`,
  color: "#000000",
  notify: true,
  problem: null,
  mail,
  calendar,
  tasks,
  contacts: false,
  label: "",
  calendarsVisible: true,
});

test("kinds of accounts keep their order", () => {
  expect(ACCOUNT_KINDS.map((kind) => kind.id)).toEqual([
    "google",
    "icloud",
    "outlook",
    "imap",
    "caldav",
  ]);
});

test("a section appears only when an account uses it", () => {
  const accounts = [account(1, true, null), account(2, true, false)];
  expect(sectionsFor(accounts)).toEqual({
    mail: true,
    calendar: false,
    tasks: false,
    contacts: false,
  });
  expect(
    accountsWith([...accounts, account(3, false, true)], "calendar"),
  ).toHaveLength(1);
  expect(accounts.map(servicesOf)).toEqual([
    ["mail", "tasks", "contacts"],
    ["mail", "calendar", "tasks", "contacts"],
  ]);
});

test("tasks also show when Google has not been asked for them yet", () => {
  expect(sectionsFor([account(1, true, null, true)]).tasks).toBe(true);
  expect(sectionsFor([account(1, true, null, null)]).tasks).toBe(true);
  const other = { ...account(1, true, null, null), kind: "icloud" };
  expect(sectionsFor([other]).tasks).toBe(false);
  const old = { ...account(1, true, null), contacts: null };
  expect(sectionsFor([old]).contacts).toBe(true);
});

test("accounts are told apart by what they are called", () => {
  const [first, second] = [account(1, true, null), account(2, true, null)];
  expect(titleOf(first, [first])).toBe("Me");
  expect(titleOf(first, [first, second])).toBe("1@example.com");
  expect(titleOf({ ...first, label: "Home" }, [first, second])).toBe("Home");
});
