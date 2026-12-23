/** Finds addresses in plain text, such as the place or the description of an event. */

export interface Piece {
  text: string;
  /** What a click opens. */
  href?: string;
}

/**
 * Apps that a link may open directly. An invitation can come from anybody, so other schemes stay
 * text. `open_externally` in src-tauri/src/app.rs has the same list.
 */
const APPS = "mailto|tel|sms|zoommtg|zoomus|msteams|tg|facetime|facetime-audio";

const PATTERN = new RegExp(
  [
    `(?<![\\p{L}\\d+.-])(?:https?://|(?:${APPS}):)[^\\s<>"«»“”]+`,
    // Without a scheme: "www.example.com", "meet.example.com/abc", "anna@example.com".
    `(?<![\\p{L}\\d@/._-])(?:www\\.[^\\s<>"«»“”]+|(?:[a-z\\d-]+\\.)+[a-z]{2,}/[^\\s<>"«»“”]+)`,
    `(?<![\\p{L}\\d@/._%+-])[\\w.%+-]+@(?:[a-z\\d-]+\\.)+[a-z]{2,}(?![\\p{L}\\d])`,
  ].join("|"),
  "giu",
);

/** Without the punctuation of the sentence around it. "(see x.org/a_(b))" keeps its inner pair. */
function trimmed(address: string): string {
  let end = address.length;
  for (; end > 0; end--) {
    const last = address.charAt(end - 1);
    if (/[.,;:!?'’*]/.test(last)) continue;
    const opening = { ")": "(", "]": "[", "}": "{" }[last];
    if (!opening) break;
    const inside = address.slice(0, end);
    if (inside.split(opening).length >= inside.split(last).length) break;
  }
  return address.slice(0, end);
}

function hrefOf(address: string): string | undefined {
  const isComplete = new RegExp(`^(?:https?|${APPS}):`, "i").test(address);
  const href = isComplete
    ? address
    : /^[^/]+@[^/]+$/.test(address)
      ? `mailto:${address}`
      : `https://${address}`;
  if (/^[a-z-]+:(?:\/\/)?$/i.test(href)) return undefined;
  return URL.canParse(href) ? href : undefined;
}

export function splitLinks(text: string): Piece[] {
  const pieces: Piece[] = [];
  let done = 0;
  for (const match of text.matchAll(PATTERN)) {
    const address = trimmed(match[0]);
    const href = hrefOf(address);
    if (!href) continue;
    if (match.index > done)
      pieces.push({ text: text.slice(done, match.index) });
    pieces.push({ text: address, href });
    done = match.index + address.length;
  }
  if (done < text.length) pieces.push({ text: text.slice(done) });
  return pieces;
}
