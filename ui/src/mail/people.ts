import type { Message } from "../lib/api";

export type ReplyKind = "reply" | "replyAll" | "forward";

/** The bare address in "Name <address>". */
export const addressOf = (person: string) =>
  (/<([^<>]*)>\s*$/.exec(person)?.[1] ?? person).trim().toLowerCase();

export const people = (list: string) =>
  list
    .split(/[,;\n]/)
    .map((person) => person.trim())
    .filter(Boolean);

/** Whom an answer goes to. */
export function answerTo(
  message: Pick<Message, "senderAddress" | "replyTo" | "recipients" | "cc">,
  kind: ReplyKind,
  own: string,
) {
  if (kind === "forward") return { to: "", cc: "" };
  const isOwn = addressOf(message.senderAddress) === addressOf(own);
  const to = isOwn
    ? message.recipients
    : message.replyTo || message.senderAddress;
  const known = new Set([own, ...people(to)].map(addressOf));
  const others = isOwn
    ? people(message.cc)
    : people([message.recipients, message.cc].join(","));
  return {
    to,
    cc:
      kind === "replyAll"
        ? others.filter((person) => !known.has(addressOf(person))).join(", ")
        : "",
  };
}
