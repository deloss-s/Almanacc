import * as api from "../lib/api";
import { account, app, attempt, showSnackbar } from "../lib/app.svelte";
import { formats, t, type MessageKey } from "../lib/i18n";
import { fromSeconds } from "../lib/dates";
import type { IconName } from "../lib/icons";

export const PLACES: { id: string; icon: IconName; label: MessageKey }[] = [
  { id: "inbox", icon: "inbox", label: "mail.inbox" },
  { id: "starred", icon: "starOutline", label: "mail.starred" },
  { id: "drafts", icon: "draft", label: "mail.drafts" },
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
  /** One account, or all of them. */
  accountId: null as number | null,
  query: "",
  list: [] as api.Conversation[],
  complete: false,
  loading: true,
  checked: [] as string[],
  open: undefined as api.Conversation | undefined,
  /** The expanded message of the open thread. */
  message: undefined as api.Message | undefined,
  unread: [] as api.UnreadCount[],
  folders: [] as api.Folder[],
  composer: undefined as api.Draft | undefined,
});

export function placeName(mailbox: string): string {
  const place = PLACES.find((item) => item.id === mailbox);
  return place ? t(place.label) : mailbox.replace(FOLDER, "");
}

export const folderMailbox = (folder: api.Folder) => FOLDER + folder.name;

export const unread = (mailbox: string, accountId: number | null = null) =>
  mail.unread
    .filter(
      (item) =>
        item.mailbox === mailbox &&
        (accountId ?? item.accountId) === item.accountId,
    )
    .reduce((sum, item) => sum + item.unread, 0);

let request = 0;

/** Loads the list again, as many rows as it had before. */
export async function refresh() {
  const current = ++request;
  const query = mail.query.trim();
  const limit = Math.max(PAGE, mail.list.length);
  const [list, counts, folders] = await Promise.all([
    query
      ? api.searchMessages(query, PAGE * 5)
      : api.conversations(mail.mailbox, mail.accountId, limit, 0),
    api.unreadCounts(),
    api.folders(),
  ]);
  // A slower answer to an older request must not replace a newer one.
  if (current !== request) return;
  mail.list = list;
  mail.complete = Boolean(query) || list.length < limit;
  mail.unread = counts;
  mail.folders = folders;
  mail.loading = false;
  const keys = new Set(list.map(key));
  mail.checked = mail.checked.filter((item) => keys.has(item));
}

export async function loadMore() {
  if (mail.complete || mail.loading) return;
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

export function show(mailbox: string, accountId: number | null = null) {
  Object.assign(mail, {
    mailbox,
    accountId,
    query: "",
    list: [],
    checked: [],
    open: undefined,
    loading: true,
  });
  app.drawerOpen = false;
  void attempt(refresh);
}

export function search(query: string) {
  mail.query = query;
  mail.open = undefined;
  mail.checked = [];
  void attempt(refresh);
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
  await attempt(async () => {
    const states: api.MessageState[] = [];
    for (const thread of threads) {
      states.push(
        ...(await api.changeThreads([thread], await contextOf(thread), change)),
      );
    }
    if (change.mailbox) {
      const moved = new Set(threads.map(key));
      const index = mail.list.findIndex((item) => moved.has(key(item)));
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

export function compose() {
  const accountId = mail.accountId ?? app.accounts[0]?.id;
  if (accountId === undefined) return;
  app.drawerOpen = false;
  mail.composer = {
    id: null,
    accountId,
    to: "",
    cc: "",
    bcc: "",
    subject: "",
    html: signature(accountId),
    attachments: [],
    quotedId: null,
  };
}

export type ReplyKind = "reply" | "replyAll" | "forward";

/** Answers a message from the account that received it. */
export function answer(message: api.Message, kind: ReplyKind) {
  const own = account(message.accountId)?.address;
  const isOwn = message.senderAddress === own;
  const others = message.recipients.split(",").map((item) => item.trim());
  const prefix = kind === "forward" ? "Fwd: " : "Re: ";
  const subject = message.subject.replace(/^((re|fwd?):\s*)+/i, "");
  mail.composer = {
    id: null,
    accountId: message.accountId,
    to:
      kind === "forward"
        ? ""
        : isOwn
          ? message.recipients
          : message.senderAddress,
    cc:
      kind === "replyAll" && !isOwn
        ? others
            .filter(
              (item) => item && item !== own && item !== message.senderAddress,
            )
            .join(", ")
        : "",
    bcc: "",
    subject: prefix + subject,
    html: signature(message.accountId),
    attachments: kind === "forward" ? [...message.attachments] : [],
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
  await attempt(refresh);
  const seconds = app.prefs.undoSendSeconds;
  // Until the timer ends the message is an ordinary draft, so closing the app loses nothing.
  const timer = setTimeout(
    () =>
      attempt(async () => {
        await api.sendDraft(id);
        app.revision += 1;
        showSnackbar({ text: t("composer.sent") });
      }),
    seconds * 1000,
  );
  if (seconds === 0) return;
  showSnackbar(
    {
      text: t("composer.sending"),
      action: {
        label: t("action.undo"),
        run: () => {
          clearTimeout(timer);
          return attempt(async () => (mail.composer = await api.draft(id)));
        },
      },
    },
    seconds,
  );
}

export const fullDate = (message: api.Message) =>
  formats.full(fromSeconds(message.receivedAt));
