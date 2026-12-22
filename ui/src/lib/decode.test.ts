import { expect, test } from "vitest";
import { decode } from "./decode";

test("old files are readable", () => {
  const bytes = (...values: number[]) => new Uint8Array(values).buffer;
  expect(decode(bytes(0xd0, 0xaf), "ru")).toBe("Я");
  expect(decode(bytes(0xdf), "ru-RU")).toBe("Я");
  expect(decode(bytes(0xdf), "de")).toBe("ß");
  expect(decode(bytes(0xff, 0xfe, 0x2f, 0x04), "ru")).toBe("Я");
});
