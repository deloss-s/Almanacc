import { expect, test } from "vitest";
import type { Contact } from "../lib/api";
import {
  byLetter,
  colorFor,
  initialsOf,
  matches,
  moved,
  numberLink,
  titleOf,
} from "./people";

const contact = (values: Partial<Contact>): Contact => ({
  id: 1,
  accountId: 1,
  lists: [1],
  givenName: "",
  middleName: "",
  familyName: "",
  company: "",
  jobTitle: "",
  emails: [],
  phones: [],
  addresses: [],
  birthday: null,
  notes: "",
  ...values,
});

test("something identifies everybody", () => {
  expect(titleOf(contact({ givenName: "Anna", familyName: "Berg" }))).toBe(
    "Anna Berg",
  );
  expect(titleOf(contact({ company: "Bakery" }))).toBe("Bakery");
  const phones = [{ label: "", value: "+46 1" }];
  expect(titleOf(contact({ phones }))).toBe("+46 1");
});

test("contacts are sorted under their letters", () => {
  const names = ["émile", "Eva", "Anna", "7up", "Борис"];
  const groups = byLetter(names.map((givenName) => contact({ givenName })));
  expect(groups.map((group) => group.letter)).toEqual(["A", "É", "Б", "#"]);
  expect(groups[1]?.contacts).toHaveLength(2);
});

test("contacts can be sorted by their last names", () => {
  const list = [
    contact({ givenName: "Zoe", familyName: "Berg" }),
    contact({ givenName: "Anna", familyName: "Olsen" }),
    contact({ company: "Nordlicht" }),
  ];
  const letters = byLetter(list, true).map((group) => group.letter);
  expect(letters).toEqual(["B", "N", "O"]);
});

test("the search finds words and numbers", () => {
  const anna = contact({
    givenName: "Anna",
    company: "Nordlicht",
    phones: [{ label: "", value: "+46 (70) 555-01" }],
  });
  expect(matches(anna, "nord ann")).toBe(true);
  expect(matches(anna, "4670 555")).toBe(true);
  expect(matches(anna, "ben")).toBe(false);
});

test("a person has initials and always the same color", () => {
  const anna = contact({ givenName: "Anna", familyName: "berg" });
  expect(initialsOf(anna)).toBe("AB");
  expect(initialsOf(contact({ company: "Bakery" }))).toBe("B");
  expect(initialsOf(contact({}))).toBe("");
  expect(colorFor(anna)).toBe(colorFor({ ...anna, id: 7, notes: "x" }));
});

test("an item gets another place", () => {
  expect(moved(["a", "b", "c"], 2, 0)).toEqual(["c", "a", "b"]);
  expect(moved(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
});

test("a number is called without its decoration", () => {
  expect(numberLink("tel", "+46 (70) 555-01")).toBe("tel:+467055501");
  expect(numberLink("tel", "*100#")).toBe("tel:*100%23");
});
