import { expect, test } from "vitest";
import { splitLinks } from "./links";

const links = (text: string) =>
  splitLinks(text).flatMap(({ href }) => href ?? []);

test("addresses are found anywhere in a text, and nothing is lost", () => {
  const text =
    "Связь: https://talk.example.ru/tg15?a=1&b=2, запись\n(www.example.com) и meet.example.com/abc-def.";
  expect(links(text)).toEqual([
    "https://talk.example.ru/tg15?a=1&b=2",
    "https://www.example.com",
    "https://meet.example.com/abc-def",
  ]);
  expect(
    splitLinks(text)
      .map((piece) => piece.text)
      .join(""),
  ).toBe(text);
});

test("the punctuation around an address does not belong to it", () => {
  expect(links("(see https://example.org/a_(b)).")).toEqual([
    "https://example.org/a_(b)",
  ]);
  expect(links("Join (https://example.org/x)")).toEqual([
    "https://example.org/x",
  ]);
  expect(links("«https://example.org/x»!")).toEqual(["https://example.org/x"]);
});

test("mail addresses and known apps open too", () => {
  expect(links("anna@example.com, tel:+4670555")).toEqual([
    "mailto:anna@example.com",
    "tel:+4670555",
  ]);
  expect(links("zoommtg://zoom.us/join?confno=1")).toEqual([
    "zoommtg://zoom.us/join?confno=1",
  ]);
  // The name in an address is not a mail address.
  expect(links("https://me@example.com/a")).toEqual([
    "https://me@example.com/a",
  ]);
});

test("everything else stays text", () => {
  for (const text of [
    "Room 4.12, and/or 10:30",
    "file:///etc/passwd",
    "javascript:alert(1)",
    "ms-msdt:/id",
    "smb://server/share",
    "https://",
    "hotel: 12",
    "",
  ])
    expect(links(text), text).toEqual([]);
});
