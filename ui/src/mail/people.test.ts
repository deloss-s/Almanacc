import { expect, test } from "vitest";
import { addressOf, answerTo, people } from "./people";

const message = {
  senderAddress: "ann@example.com",
  replyTo: "",
  recipients: "Me <ME@example.com>, Bob <bob@example.com>",
  cc: "carol@example.com, ann@example.com",
};

test("reads addresses with and without names", () => {
  expect(addressOf("Ann B <Ann@Example.com>")).toBe("ann@example.com");
  expect(people("a@b.c; d@e.f,\n , ")).toEqual(["a@b.c", "d@e.f"]);
});

test("answers the sender, and everybody else only once", () => {
  expect(answerTo(message, "reply", "me@example.com")).toEqual({
    to: "ann@example.com",
    cc: "",
  });
  expect(answerTo(message, "replyAll", "me@example.com").cc).toBe(
    "Bob <bob@example.com>, carol@example.com",
  );
  expect(answerTo(message, "forward", "me@example.com").to).toBe("");
});

test("answers where the sender wants it", () => {
  const list = { ...message, replyTo: "list@example.com" };
  expect(answerTo(list, "reply", "me@example.com").to).toBe("list@example.com");
});

test("an answer to an own message goes to its recipients", () => {
  const own = { ...message, senderAddress: "me@example.com" };
  expect(answerTo(own, "replyAll", "me@example.com")).toEqual({
    to: own.recipients,
    cc: "carol@example.com, ann@example.com",
  });
});
