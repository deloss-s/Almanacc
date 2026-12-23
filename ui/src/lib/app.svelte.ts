import {
  accountsWith,
  sectionsFor,
  titleOf,
  type AccountKind,
} from "./accounts";
import * as api from "./api";
import { t } from "./i18n";
import type { MenuItem, MenuState } from "./Menu.svelte";

export type Section = "mail" | "calendar" | "contacts" | "tasks";
export type SettingsPage =
  "general" | "accounts" | "mail" | "calendar" | "contacts";
export type CalendarView = "day" | "threeDays" | "week" | "month" | "agenda";
export type SwipeAction =
  "archive" | "trash" | "read" | "star" | "spam" | "move" | "none";

const defaults = {
  theme: "system" as "system" | "light" | "dark",
  density: "comfortable" as "comfortable" | "compact",
  section: "mail" as Section,
  panelOpen: true,
  tasksOpen: true,
  panelWidth: 248,
  listWidth: 390,
  tasksWidth: 300,
  calendarView: "week" as CalendarView,
  tasksInCalendar: true,
  /** Height of an hour in the calendar, in px. */
  hourHeight: 48,
  undoSendSeconds: 10,
  /** Reminders of new events, in minutes before the start. */
  timedReminders: [10] as number[],
  dayReminders: [0] as number[],
  contactsByFamilyName: false,
  /** The list for new contacts. 0 is the first one that is visible. */
  contactsList: 0,
  swipeRight: "archive" as SwipeAction,
  swipeLeft: "trash" as SwipeAction,
  /** Signature text by account address. */
  signatures: {} as Record<string, string>,
  /** Addresses of the accounts that are folded up in the side panels. */
  closedInMail: [] as string[],
  closedInCalendar: [] as string[],
  closedInContacts: [] as string[],
  closedInTasks: [] as string[],
  /** Task lists whose cards are folded up. */
  closedLists: [] as number[],
};

interface Snackbar {
  text: string;
  action?: { label: string; run: () => unknown };
}

/** The phone layout. A foldable phone that is open is wider. The styles use the same condition. */
const narrow = window.matchMedia(
  "(max-width: 600px), (max-width: 720px) and (pointer: fine)",
);
/**
 * The list and the message do not fit side by side. With fingers the side panel is a drawer, so
 * they fit earlier.
 */
const medium = window.matchMedia(
  "(max-width: 840px), (max-width: 1080px) and (pointer: fine)",
);
/** Fingers instead of a mouse, on a screen that is not huge. */
const touch = window.matchMedia("(pointer: coarse) and (max-width: 1280px)");
const dark = window.matchMedia("(prefers-color-scheme: dark)");

export const app = $state({
  info: undefined as api.AppInfo | undefined,
  accounts: [] as api.Account[],
  /** When whole days ring, as `HH:MM`. */
  remindAt: "09:00",
  prefs: structuredClone(defaults),
  narrow: narrow.matches,
  medium: medium.matches,
  touch: touch.matches,
  systemDark: dark.matches,
  drawerOpen: false,
  /** The page of the settings that is open. */
  settings: undefined as SettingsPage | undefined,
  /** The account to change, or the kind of a new one if it is chosen already. */
  accountOpen: undefined as
    { account?: api.Account; kind?: AccountKind } | undefined,
  syncing: false,
  /** The refresh button was used, and the answer is not complete yet. */
  refreshing: false,
  /** What a right click, two fingers or a long press opened. */
  menu: undefined as MenuState | undefined,
  /** Messages that a first sync still has to download, by account. */
  remaining: {} as Record<number, number>,
  shortcutsOpen: false,
  snackbar: undefined as Snackbar | undefined,
  /** Changes whenever local data may have changed outside the current screen. */
  revision: 0,
});

narrow.addEventListener("change", (event) => (app.narrow = event.matches));
medium.addEventListener("change", (event) => (app.medium = event.matches));
touch.addEventListener("change", (event) => (app.touch = event.matches));
dark.addEventListener("change", (event) => (app.systemDark = event.matches));

/** The side panel opens over the content instead of beside it. */
export const hasDrawer = () => app.narrow || app.touch;
/** There is no room for the tasks beside the calendar. */
export const tasksApart = () => app.narrow || (app.touch && app.medium);
/** The width of a list beside what is open. It leaves room on a foldable phone. */
export const listWidth = () =>
  app.medium
    ? "100%"
    : `min(${app.prefs.listWidth}px, ${app.touch ? 42 : 100}%)`;

let hideTimer: ReturnType<typeof setTimeout> | undefined;

export function showSnackbar(snackbar: Snackbar, seconds = 6) {
  clearTimeout(hideTimer);
  app.snackbar = snackbar;
  hideTimer = setTimeout(() => (app.snackbar = undefined), seconds * 1000);
}

export function hideSnackbar() {
  clearTimeout(hideTimer);
  app.snackbar = undefined;
}

/** Runs the button of the snackbar. Hiding the snackbar first would lose its action. */
export function runSnackbarAction() {
  const action = app.snackbar?.action;
  hideSnackbar();
  action?.run();
}

/** Runs an action and tells the user when it fails. */
export async function attempt(
  action: () => Promise<unknown>,
): Promise<boolean> {
  try {
    await action();
    return true;
  } catch (reason) {
    showSnackbar({ text: t("error.title", { reason: String(reason) }) }, 10);
    return false;
  }
}

export async function loadApp() {
  const saved = await api.uiState();
  if (saved) {
    // Unknown and missing keys must not break the app after an update.
    const values = JSON.parse(saved) as Record<string, unknown>;
    for (const key of Object.keys(defaults) as (keyof typeof defaults)[]) {
      if (typeof values[key] === typeof defaults[key])
        Object.assign(app.prefs, { [key]: values[key] });
    }
  }
  await reload();
}

export async function reload() {
  const [info, accounts, settings] = await Promise.all([
    api.appInfo(),
    api.accounts(),
    api.appSettings(),
  ]);
  app.remindAt = settings.remindAt;
  app.info = info;
  app.accounts = accounts;
  app.revision += 1;
}

/** Asks all servers for news. Every section has the same button for it. */
export async function refreshAll() {
  if (app.refreshing) return;
  app.refreshing = true;
  await attempt(async () => {
    await api.syncNow(true);
    app.accounts = await api.accounts();
    app.revision += 1;
    if (app.accounts.every((account) => !account.problem))
      showSnackbar({ text: t("sync.done") }, 3);
  });
  app.refreshing = false;
}

/** Shows a menu where the user clicked. The keyboard gives no place, so take the element's. */
export function openMenu(event: MouseEvent, items: MenuItem[]) {
  event.preventDefault();
  event.stopPropagation();
  let { clientX: x, clientY: y } = event;
  if (x === 0 && y === 0) {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    x = box.left;
    y = box.bottom;
  }
  app.menu = { x, y, items };
}

let changeTimer: ReturnType<typeof setTimeout> | undefined;

/** Shows what the core did by itself. */
export function onHubEvent(event: api.HubEvent) {
  switch (event.kind) {
    case "mailChanged":
    case "calendarChanged":
    case "tasksChanged":
    case "contactsChanged":
      // A first sync reports many changes one after another.
      changeTimer ??= setTimeout(() => {
        changeTimer = undefined;
        app.revision += 1;
      }, 300);
      break;
    case "accountsChanged":
      void attempt(async () => (app.accounts = await api.accounts()));
      break;
    case "notices":
      void attempt(async () => {
        const notices = await api.notices();
        if (notices.length > 0)
          showSnackbar(
            {
              text: notices.map((notice) => notice.text).join("\n"),
              action: { label: t("action.close"), run: () => undefined },
            },
            60,
          );
      });
      break;
    case "syncing":
      app.syncing = event.active;
      break;
    case "remaining":
      app.remaining[event.accountId] = event.messages;
      break;
    case "newMail":
      break;
  }
}

/** Says in the user's words why an account does not sync. */
export function problemText(problem: string, kind: string): string {
  if (problem.startsWith("offline")) return t("problem.offline");
  if (problem.startsWith("signIn:"))
    return t(kind === "google" ? "problem.signInAgain" : "problem.signIn");
  if (problem.startsWith("certificate:")) return t("problem.certificate");
  return t("problem.other", { reason: problem });
}

export const mailAccounts = () => accountsWith(app.accounts, "mail");
export const calendarAccounts = () => accountsWith(app.accounts, "calendar");

export const sections = () => sectionsFor(app.accounts);

/**
 * The section on the screen. The chosen one may have nothing to show any more, and with all
 * services switched off there is none.
 */
export function currentSection(): Section | undefined {
  const { section } = app.prefs;
  const available = sections();
  if (available[section]) return section;
  if (available.mail) return "mail";
  if (available.calendar) return "calendar";
  if (available.contacts) return "contacts";
  return available.tasks ? "tasks" : undefined;
}

export const account = (id: number) =>
  app.accounts.find((item) => item.id === id);

/** What the user calls an account. */
export const accountTitle = (item: api.Account | undefined) =>
  item ? titleOf(item, app.accounts) : "";

export function openSection(section: Section) {
  app.prefs.section = section;
  app.drawerOpen = false;
}

export function openSettings(page: SettingsPage = "general") {
  app.settings = page;
  app.drawerOpen = false;
}
