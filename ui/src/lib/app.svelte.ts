import * as api from "./api";
import { t } from "./i18n";

export type Section = "mail" | "calendar" | "tasks";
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
};

interface Snackbar {
  text: string;
  action?: { label: string; run: () => unknown };
}

/** Below this width the app uses the phone layout. */
const narrow = window.matchMedia("(max-width: 720px)");
/** Below this width the list and the message do not fit side by side. */
const medium = window.matchMedia("(max-width: 1080px)");
const dark = window.matchMedia("(prefers-color-scheme: dark)");

export const app = $state({
  info: undefined as api.AppInfo | undefined,
  accounts: [] as api.Account[],
  prefs: structuredClone(defaults),
  narrow: narrow.matches,
  medium: medium.matches,
  systemDark: dark.matches,
  drawerOpen: false,
  settingsOpen: false,
  shortcutsOpen: false,
  snackbar: undefined as Snackbar | undefined,
  /** Changes whenever local data may have changed outside the current screen. */
  revision: 0,
});

narrow.addEventListener("change", (event) => (app.narrow = event.matches));
medium.addEventListener("change", (event) => (app.medium = event.matches));
dark.addEventListener("change", (event) => (app.systemDark = event.matches));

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

export const account = (id: number) =>
  app.accounts.find((item) => item.id === id);

export function openSection(section: Section) {
  app.prefs.section = section;
  app.drawerOpen = false;
}
