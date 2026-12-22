import { expect, test } from "vitest";
import type { Contact } from "../lib/api";
import { byLetter, matches, titleOf } from "./people";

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
