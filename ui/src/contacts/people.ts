import type { Contact } from "../lib/api";

/** The name to show, or whatever else identifies the person. The core has the same rule. */
export const titleOf = (contact: Contact) =>
  [contact.givenName, contact.middleName, contact.familyName]
    .filter(Boolean)
    .join(" ") ||
  contact.company ||
  contact.emails[0]?.value ||
  contact.phones[0]?.value ||
  "";

const digits = (text: string) => text.replace(/\D/g, "");

/** Whether every word of the search is somewhere in the contact. */
export function matches(contact: Contact, query: string) {
  const text = [
    titleOf(contact),
    contact.company,
    contact.jobTitle,
    contact.notes,
    ...contact.emails.map((item) => item.value),
    ...contact.phones.map((item) => item.value),
    ...contact.addresses.flatMap((item) => [
      item.street,
      item.city,
      item.country,
    ]),
  ]
    .join("\n")
    .toLowerCase();
  // People write the same number with spaces, brackets and dashes, or without.
  const isNumber = /^[\d\s()+./-]+$/.test(query) && digits(query).length > 1;
  if (
    isNumber &&
    contact.phones.some((item) => digits(item.value).includes(digits(query)))
  )
    return true;
  return query
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}

/** Sorts contacts and puts them under the first letter of their names. */
export function byLetter(contacts: Contact[]) {
  const { compare } = new Intl.Collator(undefined, { sensitivity: "base" });
  const sorted = contacts
    .map((contact) => ({ contact, title: titleOf(contact) }))
    .sort((a, b) => compare(a.title, b.title));
  const groups: { letter: string; contacts: Contact[] }[] = [];
  const others: Contact[] = [];
  for (const { contact, title } of sorted) {
    // An accent that can be taken off does not make another letter: É goes under E.
    const first = title.charAt(0).toUpperCase();
    if (!/\p{L}/u.test(first)) {
      others.push(contact);
      continue;
    }
    const last = groups.at(-1);
    if (last && compare(last.letter, first) === 0) last.contacts.push(contact);
    else groups.push({ letter: first, contacts: [contact] });
  }
  if (others.length > 0) groups.push({ letter: "#", contacts: others });
  return groups;
}
