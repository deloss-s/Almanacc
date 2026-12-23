import * as api from "../lib/api";
import { app, attempt, showSnackbar } from "../lib/app.svelte";
import type { MenuItem } from "../lib/Menu.svelte";
import { chooseFiles, exportFile, importFiles } from "../lib/files";
import { t } from "../lib/i18n";
import { byLetter, matches, moved } from "./people";

export const contacts = $state({
  lists: [] as api.ContactList[],
  items: [] as api.Contact[],
  query: "",
  /** The list that is shown alone. */
  only: undefined as number | undefined,
  /** The contact on the screen. */
  open: undefined as number | undefined,
  editing: undefined as api.Contact | undefined,
});

export async function refreshContacts() {
  const [lists, items] = await Promise.all([
    api.contactLists(),
    api.contacts(),
  ]);
  contacts.lists = lists;
  contacts.items = items;
  if (!lists.some((list) => list.id === contacts.only && list.visible))
    contacts.only = undefined;
  if (!items.some((item) => item.id === contacts.open))
    contacts.open = undefined;
}

/** What the list shows, by letter. */
export const shownContacts = () =>
  byLetter(
    contacts.items.filter(
      (item) =>
        (contacts.only === undefined || item.lists.includes(contacts.only)) &&
        matches(item, contacts.query.trim()),
    ),
    app.prefs.contactsByFamilyName,
  );

/** Opens the next or previous contact. */
export function stepContact(direction: 1 | -1) {
  const all = shownContacts().flatMap((group) => group.contacts);
  const index = all.findIndex((item) => item.id === contacts.open);
  const next = index < 0 ? all[0] : all[index + direction];
  if (next?.id) contacts.open = next.id;
}

export const editable = () => contacts.lists.filter((list) => !list.readOnly);

/** An empty contact, or `undefined` if there is no list for it. */
export function newContact(
  list = editable().find((item) => item.id === contacts.only) ??
    editable().find((item) => item.id === app.prefs.contactsList) ??
    editable().find((item) => item.visible) ??
    editable()[0],
): api.Contact | undefined {
  if (!list) return undefined;
  return {
    id: null,
    accountId: list.accountId,
    lists: [list.id],
    givenName: "",
    middleName: "",
    familyName: "",
    company: "",
    jobTitle: "",
    emails: [{ label: "home", value: "" }],
    phones: [{ label: "mobile", value: "" }],
    addresses: [],
    birthday: null,
    notes: "",
  };
}

/** Opens the editor with a copy, so that nothing changes before it is saved. */
export function editContact(contact: api.Contact | undefined) {
  if (contact) contacts.editing = $state.snapshot(contact);
  else showSnackbar({ text: t("contacts.noList") });
}

export const saveContact = (contact: api.Contact) =>
  attempt(async () => {
    const id = await api.saveContact($state.snapshot(contact));
    contacts.editing = undefined;
    await refreshContacts();
    if (contacts.items.some((item) => item.id === id)) contacts.open = id;
  });

/** Moves a number or an address of a contact. The first one is the main one, for the server too. */
export async function reorder(
  contact: api.Contact,
  kind: "phones" | "emails",
  from: number,
  to: number,
) {
  const changed = {
    ...$state.snapshot(contact),
    [kind]: moved($state.snapshot(contact)[kind], from, to),
  };
  contacts.items = contacts.items.map((item) =>
    item.id === contact.id ? changed : item,
  );
  const saved = await attempt(() => api.saveContact(changed));
  await attempt(refreshContacts);
  const first = changed[kind][0]?.value;
  if (saved && first && (from === 0 || to === 0))
    showSnackbar({ text: t("contacts.nowMain", { value: first }) }, 3);
}

export async function removeContact(contact: api.Contact) {
  const { id } = contact;
  if (id === null) return;
  const copy = $state.snapshot(contact);
  await attempt(async () => {
    await api.deleteContact(id);
    contacts.editing = undefined;
    await refreshContacts();
    showSnackbar({
      text: t("contacts.deleted"),
      action: { label: t("action.undo"), run: () => saveContact(copy) },
    });
  });
}

/** Saves a list, or all contacts of an account, to a file. */
export function contactMenu(contact: api.Contact): MenuItem[] {
  const readOnly = contacts.lists.some(
    (list) => list.readOnly && contact.lists.includes(list.id),
  );
  const items: MenuItem[] = [
    {
      icon: "people",
      label: t("action.open"),
      run: () => (contacts.open = contact.id ?? undefined),
    },
  ];
  if (!readOnly)
    items.push(
      {
        icon: "edit",
        label: t("action.edit"),
        run: () => editContact(contact),
      },
      {
        icon: "trash",
        label: t("action.delete"),
        run: () => removeContact(contact),
      },
    );
  return items;
}

export const exportContacts = (
  accountId: number,
  list: api.ContactList | undefined,
  name: string,
) =>
  attempt(async () => {
    showSnackbar({ text: t("contacts.exporting", { name }) }, 60);
    await exportFile(() => api.exportContacts(accountId, list?.id ?? null));
  });

export const importContacts = (list: api.ContactList) =>
  chooseFiles(".vcf,.vcard,text/vcard,text/x-vcard", (files) =>
    importFiles(
      list.name,
      files,
      (text) => api.importContacts(list.id, text),
      refreshContacts,
    ),
  );
