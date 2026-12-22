import type { Conversation } from "../lib/api";
import { app, type SwipeAction } from "../lib/app.svelte";
import type { IconName } from "../lib/icons";
import type { MenuItem } from "../lib/Menu.svelte";
import { t, type MessageKey } from "../lib/i18n";
import { change, folderMailbox, mail } from "./mail.svelte";

/** Everything that can be done with whole threads, for toolbars, menus and keys. */
export function threadActions(threads: Conversation[]) {
  const unread = threads.some((thread) => thread.unread);
  const starred =
    threads.length > 0 && threads.every((thread) => thread.starred);
  const move = (mailbox: string) => () => change(threads, { mailbox });
  const place = mail.query.trim() ? "" : mail.mailbox;
  const items: (MenuItem & { id: string; hidden?: boolean })[] = [
    {
      id: "inbox",
      icon: "inbox",
      label: t(place === "spam" ? "action.notSpam" : "action.toInbox"),
      run: move("inbox"),
      hidden: !["archive", "spam", "trash"].includes(place),
    },
    {
      id: "archive",
      icon: "archive",
      label: t("action.archive"),
      run: move("archive"),
      hidden: ["archive", "spam", "trash", "sent"].includes(place),
    },
    {
      id: "trash",
      icon: "trash",
      label: t("action.trash"),
      run: move("trash"),
      hidden: place === "trash",
    },
    {
      id: "read",
      icon: unread ? "markRead" : "markUnread",
      label: t(unread ? "action.markRead" : "action.markUnread"),
      run: () => change(threads, { unread: !unread }),
    },
    {
      id: "star",
      icon: starred ? "star" : "starOutline",
      label: t(starred ? "action.unstar" : "action.star"),
      run: () => change(threads, { starred: !starred }),
    },
    {
      id: "spam",
      icon: "spam",
      label: t("action.spam"),
      run: move("spam"),
      hidden: ["spam", "trash", "sent"].includes(place),
    },
  ];
  return items.filter((item) => !item.hidden);
}

/** The menu of a thread. `openFolders` shows the places to move it to. */
export function threadMenu(
  threads: Conversation[],
  openFolders: () => void,
): MenuItem[] {
  const actions = threadActions(threads);
  const notSpam = !mail.query.trim() && mail.mailbox === "spam";
  const order = ["trash", notSpam ? "inbox" : "spam", "star", "read"];
  return [
    {
      icon: "move",
      label: t("action.moveToFolder"),
      run: openFolders,
    },
    ...order.flatMap((id) => actions.find((item) => item.id === id) ?? []),
  ];
}

/** Places to move threads to. Folders belong to one account, so mixed selections have none. */
export function moveTargets(threads: Conversation[]): MenuItem[] {
  const owner = threads[0]?.accountId;
  const folders = threads.every((thread) => thread.accountId === owner)
    ? mail.folders.filter((folder) => folder.accountId === owner)
    : [];
  const places: { id: string; icon: IconName; label: string }[] = [
    { id: "inbox", icon: "inbox", label: t("mail.inbox") },
    { id: "archive", icon: "archive", label: t("mail.archive") },
    ...folders.map((folder) => ({
      id: folderMailbox(folder),
      icon: "folder" as const,
      label: folder.name,
    })),
  ];
  return places
    .filter((place) => place.id !== mail.mailbox)
    .map(({ id, icon, label }) => ({
      icon,
      label,
      run: () => change(threads, { mailbox: id }),
    }));
}

export const SWIPES: Record<
  SwipeAction,
  { icon: IconName; label: MessageKey }
> = {
  archive: { icon: "archive", label: "action.archive" },
  trash: { icon: "trash", label: "action.trash" },
  read: { icon: "markRead", label: "keys.unread" },
  star: { icon: "star", label: "action.star" },
  spam: { icon: "spam", label: "action.spam" },
  move: { icon: "move", label: "action.moveToFolder" },
  none: { icon: "close", label: "swipe.none" },
};

export interface Swipe {
  id: SwipeAction;
  icon: IconName;
  label: string;
  /** The message goes to another place. */
  leaves: boolean;
  /** Gets the message on the screen, for a menu. */
  run: (row: DOMRect) => unknown;
}

/** What a swipe does with this thread, if it can be done here. */
export function swipeAction(
  id: SwipeAction,
  thread: Conversation,
): Swipe | undefined {
  if (id === "move") {
    return {
      id,
      icon: "move",
      label: t("action.moveToFolder"),
      leaves: false,
      run: (row) =>
        (app.menu = {
          x: row.left + row.width / 3,
          y: row.bottom,
          items: moveTargets([thread]),
        }),
    };
  }
  const item = threadActions([thread]).find((each) => each.id === id);
  if (!item?.icon) return undefined;
  const leaves = ["archive", "trash", "spam"].includes(id);
  return { id, icon: item.icon, label: item.label, leaves, run: item.run };
}
