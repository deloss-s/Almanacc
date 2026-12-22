/** Placement of events in a day column. */

export interface Span {
  start: number;
  end: number;
}

export interface Placed<T> {
  item: T;
  column: number;
  /** Number of columns that share the space. */
  columns: number;
}

/** Puts overlapping spans side by side. Spans that do not overlap get the full width. */
export function placeOverlaps<T extends Span>(spans: T[]): Placed<T>[] {
  const sorted = [...spans].sort((a, b) => a.start - b.start || b.end - a.end);
  const placed: Placed<T>[] = [];
  let group: Placed<T>[] = [];
  let columnEnds: number[] = [];
  const closeGroup = () => {
    for (const entry of group) entry.columns = columnEnds.length;
    group = [];
    columnEnds = [];
  };
  for (const item of sorted) {
    if (columnEnds.every((end) => end <= item.start)) closeGroup();
    let column = columnEnds.findIndex((end) => end <= item.start);
    if (column < 0) column = columnEnds.length;
    columnEnds[column] = item.end;
    const entry = { item, column, columns: 1 };
    group.push(entry);
    placed.push(entry);
  }
  closeGroup();
  return placed;
}

/** Offsets of rows with different heights, plus the total height at the end. */
export function rowOffsets(heights: number[]): number[] {
  const offsets = [0];
  for (const height of heights) offsets.push((offsets.at(-1) ?? 0) + height);
  return offsets;
}

/** Index of the row at a scroll position. */
export function rowAt(offsets: number[], position: number): number {
  let low = 0;
  let high = Math.max(0, offsets.length - 2);
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if ((offsets[middle] ?? 0) <= position) low = middle;
    else high = middle - 1;
  }
  return low;
}
