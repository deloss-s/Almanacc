import { expect, test } from "vitest";
import {
  ACCOUNT_KINDS,
  accountsWith,
  sectionsFor,
  servicesOf,
} from "./accounts";
import type { Account } from "./api";

const account = (
  id: number,
  mail: boolean | null,
  calendar: boolean | null,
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
  expect(sectionsFor(accounts, false)).toEqual({
    mail: true,
    calendar: false,
    tasks: false,
  });
  expect(accountsWith([...accounts, account(3, false, true)], "calendar")).toHaveLength(1);
  expect(accounts.map(servicesOf)).toEqual([["mail"], ["mail", "calendar"]]);
});
