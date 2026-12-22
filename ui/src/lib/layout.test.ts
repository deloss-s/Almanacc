import { expect, it } from "vitest";
import { placeOverlaps, rowAt, rowOffsets } from "./layout";

const span = (start: number, end: number) => ({ start, end });

it("places overlapping events side by side and reuses free columns", () => {
  const placed = placeOverlaps([
    span(0, 60),
    span(30, 90),
    span(60, 120),
    span(200, 210),
  ]);
  expect(placed.map(({ column, columns }) => [column, columns])).toEqual([
    [0, 2],
    [1, 2],
    [0, 2],
    [0, 1],
  ]);
});

it("finds rows by scroll position", () => {
  const offsets = rowOffsets([30, 70, 70]);
  expect(offsets).toEqual([0, 30, 100, 170]);
  expect([0, 29, 30, 99, 100, 169, 999].map((y) => rowAt(offsets, y))).toEqual([
    0, 0, 1, 1, 2, 2, 2,
  ]);
  expect(rowAt(rowOffsets([]), 10)).toBe(0);
});
