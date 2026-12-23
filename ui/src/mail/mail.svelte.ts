import * as api from "../lib/api";
import {
  account,
  app,
  attempt,
  showSnackbar,
  mailAccounts,
} from "../lib/app.svelte";
import { formats, t, type MessageKey } from "../lib/i18n";
import { fromSeconds } from "../lib/dates";
import type { IconName } from "../lib/icons";
import { answerTo, type ReplyKind } from "./people";

export const PLACES: { id: string; icon: IconName; label: MessageKey }[] = [
  { id: "inbox", icon: "inbox", label: "mail.inbox" },
  { id: "starred", icon: "starOutline", label: "mail.starred" },
  { id: "drafts", icon: "draft", label: "mail.drafts" },
  { id: "outbox", icon: "outbox", label: "mail.outbox" },
  { id: "sent", icon: "send", label: "mail.sent" },
  { id: "archive", icon: "archive", label: "mail.archive" },
  { id: "spam", icon: "spam", label: "mail.spam" },
  { id: "trash", icon: "trash", label: "mail.trash" },
];

const FOLDER = "folder:";
const PAGE = 100;

export const key = (thread: api.ThreadRef) =>
  `${thread.accountId}/${thread.threadId}`;

export const mail = $state({
  mailbox: "inbox",
  /** The account whose mailbox is on the screen. `null` until the accounts are known. */
  accountId: null as number | null,
  query: "",
  list: [] as api.Conversation[],
  complete: false,
  /** The servers have no older mail for this list, or they cannot be asked now. */
  exhausted: false,
  /** What the servers do for a search. */
  serverSearch: undefined as "running" | "failed" | undefined,
  loading: true,
  checked: [] as string[],
  open: undefined as api.Conversation | undefined,
  /** The open thread hides everything around it. */
  full: false,
  /** The expanded message of the open thread. */
  message: undefined as api.Message | undefined,
  unread: [] as api.UnreadCount[],
  folders: [] as api.Folder[],
  composer: undefined as api.Draft | undefined,
  /** The trash is being emptied. Until then it looks empty already. */
  emptying: false,
});

export function placeName(mailbox: string): string {
  const place = PLACES.find((item) => item.id === mailbox);
  return place ? t(place.label) : mailbox.replace(FOLDER, "");
}

export const folderMailbox = (folder: api.Folder) => FOLDER + folder.name;

/** Counts one account, or all of them. */
export const unread = (mailbox: string, accountId?: number) =>
  mail.unread
    .filter(
      (item) =>
        item.mailbox === mailbox &&
        (accountId ?? item.accountId) === item.accountId,
    )
    .reduce((sum, item) => sum + item.unread, 0);

let request = 0;

/** Loads the list again, with as many rows as it had before and some more. */
export async function refresh(more = 0) {
  const own = mailAccounts();
  if (own.every((item) => item.id !== mail.accountId))
    // The first start, or the account has gone.
    Object.assign(mail, {
      mailbox: "inbox",
      accountId: own[0]?.id ?? null,
      list: [],
      checked: [],
      open: undefined,
      exhausted: false,
    });
  const current = ++request;
  const query = mail.query.trim();
  const limit = Math.max(PAGE, mail.list.length + more);
  const [list, counts, folders] = await Promise.all([
    query
      ? api.searchMessages(query, PAGE * 5)
      : api.conversations(mail.mailbox, mail.accountId, limit, 0),
    api.unreadCounts(),
    api.folders(),
  ]);
  // A slower answer to an older request must not replace a newer one.
  if (current !== request) return;
  mail.list = mail.emptying && mail.mailbox === "trash" ? [] : list;
  mail.complete = Boolean(query) || list.length < limit;
  mail.unread = counts;
  mail.folders = folders;
  mail.loading = false;
  const keys = new Set(list.map(key));
  mail.checked = mail.checked.filter((item) => keys.has(item));
}

export async function loadMore() {
  if (mail.loading) return;
  if (mail.complete) {
    await loadOlder();
    return;
  }
  mail.loading = true;
  const current = request;
  const more = await api.conversations(
    mail.mailbox,
    mail.accountId,
    PAGE,
    mail.list.length,
  );
  mail.loading = false;
  if (current !== request) return;
  const known = new Set(mail.list.map(key));
  mail.list.push(...more.filter((item) => !known.has(key(item))));
  mail.complete = more.length < PAGE;
}

/** Asks the servers for older mail when all local mail is in the list. */
async function loadOlder() {
  if (mail.exhausted || mail.query.trim()) return;
  mail.loading = true;
  const { mailbox, accountId } = mail;
  const isSame = () =>
    mail.mailbox === mailbox && mail.accountId === accountId && !mail.query;
  try {
    const count = await api.loadOlder(mailbox, accountId);
    if (!isSame()) return;
    if (count > 0) await refresh(PAGE);
    else mail.exhausted = true;
  } catch {
    // The account itself shows what is wrong with its server.
    if (isSame()) mail.exhausted = true;
  } finally {
    if (isSame()) mail.loading = false;
  }
}

export function show(mailbox: string, accountId: number) {
  Object.assign(mail, {
    mailbox,
    accountId,
    query: "",
    list: [],
    checked: [],
    open: undefined,
    loading: true,
    exhausted: false,
    serverSearch: undefined,
  });
  app.drawerOpen = false;
  return attempt(() => refresh());
}

/** Opens a thread of the inbox for a notification, and answers the message `replyTo`. */
export async function openFromInbox(thread: api.ThreadRef, replyTo?: number) {
  await show("inbox", thread.accountId);
  // Not from `mail.list`: another refresh may be filling it at this moment.
  await attempt(async () => {
    const list = await api.conversations("inbox", thread.accountId, PAGE, 0);
    const found = list.find((item) => key(item) === key(thread));
    // It may have been moved elsewhere meanwhile. Then the inbox is enough.
    if (!found) return;
    await open(found);
    // What is being written already stays.
    if (replyTo === undefined || mail.composer) return;
    const messages = await api.thread(thread, "inbox");
    const message = messages.find((item) => item.id === replyTo);
    if (message) answer(message, "reply");
  });
}

/** Keeps the folder on the screen when it has a new name, or leaves it when it is deleted. */
export function followFolder(accountId: number, name: string, to?: string) {
  const old = FOLDER + name;
  const isHere =
    mail.accountId === accountId &&
    (mail.mailbox === old ||
      (to !== undefined && mail.mailbox.startsWith(`${old}/`)));
  if (!isHere) void attempt(() => refresh());
  else if (to === undefined) show("inbox", accountId);
  else show(FOLDER + to + mail.mailbox.slice(old.length), accountId);
}

export function search(query: string) {
  mail.query = query;
  mail.open = undefined;
  mail.checked = [];
  mail.exhausted = false;
  void attempt(() => refresh());
  clearTimeout(searchTimer);
  mail.serverSearch = undefined;
  if (query.trim().length < 2) return;
  searchTimer = setTimeout(() => void searchServers(query), 600);
}

let searchTimer: ReturnType<typeof setTimeout> | undefined;

/** Adds results from the servers to the local ones. */
async function searchServers(query: string) {
  mail.serverSearch = "running";
  let failed = false;
  let found: number;
  try {
    found = await api.searchServers(query);
  } catch {
    failed = true;
    // Other accounts may have found something.
    found = 1;
  }
  if (mail.query !== query) return;
  mail.serverSearch = failed ? "failed" : undefined;
  if (found > 0) await attempt(() => refresh());
}

/** Search finds mail everywhere, so its rows are treated like those of the whole account. */
const contextOf = async (thread: api.Conversation) => {
  if (!mail.query.trim()) return mail.mailbox;
  const messages = await api.thread(thread, "inbox");
  return (
    messages.findLast((message) => message.mailbox !== "sent")?.mailbox ??
    "sent"
  );
};

export async function open(thread: api.Conversation | undefined) {
  if (thread && mail.mailbox === "drafts" && !mail.query.trim()) {
    await attempt(
      async () => (mail.composer = await api.draft(thread.messageId)),
    );
    return;
  }
  if (thread && mail.mailbox === "outbox" && !mail.query.trim()) {
    await takeBack(thread.messageId);
    return;
  }
  // An answer must never go to a message of the thread that was open before.
  if (!thread || !mail.open || key(thread) !== key(mail.open))
    mail.message = undefined;
  mail.open = thread;
  if (thread?.unread) await change([thread], { unread: false }, true);
}

/** Opens the next or previous row. */
export function step(direction: 1 | -1) {
  const index = mail.list.findIndex(
    (item) => mail.open && key(item) === key(mail.open),
  );
  const next = index < 0 ? mail.list[0] : mail.list[index + direction];
  if (next) void open(next);
}

export const targets = () =>
  mail.checked.length > 0
    ? mail.list.filter((item) => mail.checked.includes(key(item)))
    : mail.open
      ? [mail.open]
      : [];

/** Applies a change now and offers to undo a move. */
export async function change(
  threads: api.Conversation[],
  change: api.MailChange,
  silent = false,
): Promise<void> {
  if (threads.length === 0) return;
  const moved = new Set(threads.map(key));
  const index = mail.list.findIndex((item) => moved.has(key(item)));
  const saved = await attempt(async () => {
    const states: api.MessageState[] = [];
    // The list closes the gap at once. Starred mail and search results can stay where they are.
    if (change.mailbox && !mail.query.trim() && mail.mailbox !== "starred")
      mail.list = mail.list.filter((item) => !moved.has(key(item)));
    for (const thread of threads) {
      states.push(
        ...(await api.changeThreads([thread], await contextOf(thread), change)),
      );
    }
    if (change.mailbox) {
      const wasOpen = mail.open && moved.has(key(mail.open));
      mail.checked = [];
      await refresh();
      if (wasOpen) {
        // On a wide window the next message takes the place of the moved one.
        const next = app.medium
          ? undefined
          : mail.list[Math.min(index, mail.list.length - 1)];
        mail.open = undefined;
        if (next && index >= 0) await open(next);
      }
      if (states.length > 0) {
        const values = {
          count: threads.length,
          place: placeName(change.mailbox),
        };
        showSnackbar({
          text: t("mail.moved", values),
          action: {
            label: t("action.undo"),
            run: () =>
              attempt(async () => {
                await api.restoreMessages(states);
                await refresh();
              }),
          },
        });
      }
      return;
    }
    await refresh();
    const current = mail.open;
    if (current)
      mail.open = {
        ...(mail.list.find((i) => key(i) === key(current)) ?? current),
      };
    if (!silent) mail.checked = [];
  });
  // What could not be moved is in the list again.
  if (!saved && change.mailbox) await attempt(() => refresh());
}

/** Deletes everything in the trash for good. The list is empty at once. */
export async function emptyTrash() {
  const owner = account(mail.accountId ?? 0);
  if (!owner || mail.mailbox !== "trash") return;
  mail.list = [];
  mail.checked = [];
  mail.open = undefined;
  mail.emptying = true;
  showSnackbar({ text: t("trash.emptying") }, 120);
  try {
    await api.emptyTrash(owner.id);
    showSnackbar({ text: t("trash.done") }, 4);
  } catch (reason) {
    // Accounts from before the app could delete for good lack a permission.
    const needsSignIn =
      owner.kind === "google" && String(reason).includes("permission");
    showSnackbar(
      needsSignIn
        ? {
            text: t("trash.signIn"),
            action: {
              label: t("google.again"),
              run: () => (app.accountOpen = { account: owner }),
            },
          }
        : { text: t("error.title", { reason: String(reason) }) },
      20,
    );
  }
  mail.emptying = false;
  await attempt(() => refresh());
}

export const toggleStar = (thread: api.Conversation) =>
  change([thread], { starred: !thread.starred }, true);

const escapeHtml = (text: string) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function signature(accountId: number): string {
  const text = app.prefs.signatures[account(accountId)?.address ?? ""]?.trim();
  return text
    ? `<p><br></p><p>${escapeHtml(text).replace(/\n/g, "<br>")}</p>`
    : "<p><br></p>";
}

/** Starts a message, to nobody or to an address. */
export function composeTo(to: string) {
  const accountId = mail.accountId ?? mailAccounts()[0]?.id;
  if (accountId === undefined) return;
  app.drawerOpen = false;
  mail.composer = {
    id: null,
    accountId,
    to,
    cc: "",
    bcc: "",
    subject: "",
    html: signature(accountId),
    attachments: [],
    quotedId: null,
  };
}

export const compose = () => composeTo("");

/** Answers a message from the account that received it. */
export function answer(message: api.Message, kind: ReplyKind) {
  const own = account(message.accountId)?.address ?? "";
  const prefix = kind === "forward" ? "Fwd: " : "Re: ";
  const subject = message.subject.replace(/^((re|fwd?):\s*)+/i, "");
  mail.composer = {
    id: null,
    accountId: message.accountId,
    ...answerTo(message, kind, own),
    bcc: "",
    subject: prefix + subject,
    html: signature(message.accountId),
    attachments:
      kind === "forward"
        ? message.attachments
            .map((file, index) => ({
              ...file,
              source: file.source ?? { message: message.id, index },
            }))
            // Images inside the text come with the quoted message.
            .filter((file) => !file.content_id)
        : [],
    quotedId: message.id,
  };
}

/** Answers the expanded message, or the newest one when the thread is still loading. */
export async function answerOpen(kind: ReplyKind) {
  const thread = mail.open;
  if (!thread) return;
  await attempt(async () => {
    const context = mail.query.trim() ? "inbox" : mail.mailbox;
    const message = mail.message ?? (await api.thread(thread, context)).at(-1);
    if (message && mail.open && key(mail.open) === key(thread))
      answer(message, kind);
  });
}

let saving: Promise<unknown> = Promise.resolve();

/** Saves a draft. Saves run one after another, so that a new draft is never created twice. */
export function persist(draft: api.Draft): Promise<boolean> {
  const result = saving.then(() =>
    attempt(async () => {
      draft.id = await api.saveDraft($state.snapshot(draft));
    }),
  );
  saving = result;
  return result;
}

export async function discard(draft: api.Draft) {
  mail.composer = undefined;
  await saving;
  const { id } = draft;
  if (id === null) return;
  await attempt(async () => {
    await api.deleteDraft(id);
    await refresh();
  });
}

/** Closes the composer and sends the draft after the undo delay. */
export async function send(draft: api.Draft) {
  if (!(await persist(draft)) || draft.id === null) return;
  const { id } = draft;
  mail.composer = undefined;
  const seconds = app.prefs.undoSendSeconds;
  // The core sends it after the delay, even when this window is closed or the app restarts.
  if (!(await attempt(() => api.sendDraft(id, seconds)))) return;
  await attempt(() => refresh());
  if (seconds === 0) return;
  showSnackbar(
    {
      text: t("composer.sending"),
      action: {
        label: t("action.undo"),
        run: () => takeBack(id),
      },
    },
    seconds,
  );
}

/** Opens a message from the outbox for editing, unless it is on its way already. */
async function takeBack(id: number) {
  await attempt(async () => {
    if (await api.cancelSend(id)) mail.composer = await api.draft(id);
    else showSnackbar({ text: t("composer.tooLate") });
    await refresh();
  });
}

export const fullDate = (message: api.Message) =>
  formats.full(fromSeconds(message.receivedAt));
