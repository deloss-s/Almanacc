import {
  accountsWith,
  sectionsFor,
  titleOf,
  type AccountKind,
} from "./accounts";
import * as api from "./api";
import { t } from "./i18n";

export type Section = "mail" | "calendar" | "contacts" | "tasks" | "accounts";
export type CalendarView = "day" | "week" | "month" | "agenda";
export type SwipeAction = "archive" | "trash" | "read" | "star" | "none";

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
  undoSendSeconds: 10,
  swipeRight: "archive" as SwipeAction,
  swipeLeft: "trash" as SwipeAction,
  /** Signature text by account address. */
  signatures: {} as Record<string, string>,
  /** Addresses of the accounts that are folded up in the side panels. */
  closedInMail: [] as string[],
  closedInCalendar: [] as string[],
  closedInContacts: [] as string[],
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
  prefs: structuredClone(defaults),
  narrow: narrow.matches,
  medium: medium.matches,
  touch: touch.matches,
  systemDark: dark.matches,
  drawerOpen: false,
  settingsOpen: false,
  /** The account to change, or the kind of a new one if it is chosen already. */
  accountOpen: undefined as
    { account?: api.Account; kind?: AccountKind } | undefined,
  syncing: false,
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
/** The tasks have a screen of their own instead of a place beside the calendar. */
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
  const [info, accounts] = await Promise.all([api.appInfo(), api.accounts()]);
  app.info = info;
  app.accounts = accounts;
  app.revision += 1;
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
  if (problem === "offline") return t("problem.offline");
  if (problem.startsWith("signIn:"))
    return t(kind === "google" ? "problem.signInAgain" : "problem.signIn");
  if (problem.startsWith("certificate:")) return t("problem.certificate");
  return t("problem.other", { reason: problem });
}

export const mailAccounts = () => accountsWith(app.accounts, "mail");
/** The accounts with something for the calendar, be it only tasks. */
export const calendarAccounts = () =>
  app.accounts.filter((item) => item.calendar === true || item.tasks === true);

export const sections = () => sectionsFor(app.accounts);

/** The section on the screen. The chosen one may have nothing to show any more. */
export function currentSection(): Section {
  const { section } = app.prefs;
  const available = sections();
  if (section === "accounts") return section;
  // The tasks have a screen of their own only on a phone.
  if (section === "tasks" && available.tasks)
    return tasksApart() ? section : "calendar";
  if (section !== "tasks" && available[section]) return section;
  if (available.mail) return "mail";
  if (available.calendar) return "calendar";
  return available.contacts ? "contacts" : "accounts";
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
