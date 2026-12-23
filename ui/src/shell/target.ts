import { app, attempt, openSection, showSnackbar } from "../lib/app.svelte";
import {
  calendar,
  edit,
  newEvent,
  openPopover,
  refreshCalendar,
} from "../calendar/calendar.svelte";
import * as api from "../lib/api";
import { addDays, fromIso, toIso, toSeconds } from "../lib/dates";
import { t } from "../lib/i18n";
import { openFromInbox } from "../mail/mail.svelte";
import {
  createTask,
  newTask,
  refreshTasks,
  tasks,
} from "../tasks/tasks.svelte";

/** What was tapped in a widget or a notification of Android. See Widgets.kt and MailNotifier.kt. */
interface Target {
  kind:
    | "day"
    | "event"
    | "newEvent"
    | "tasks"
    | "task"
    | "newTask"
    | "mail"
    | "message"
    | "reply";
  id?: number;
  /** An ISO date. */
  day?: string;
  accountId?: number;
  threadId?: string;
}

/** A widget can show what is hidden in the app. */
const explainHidden = () => showSnackbar({ text: t("widget.hidden") });

export function openTarget(json: string) {
  const { kind, id, day, accountId, threadId } = JSON.parse(json) as Target;
  // What was open belongs to an earlier visit. A message that is being written stays.
  app.menu = undefined;
  app.settings = undefined;
  calendar.popover = undefined;
  calendar.task = undefined;
  calendar.editing = undefined;
  tasks.editing = undefined;
  if (["day", "event", "newEvent"].includes(kind)) {
    calendar.query = "";
    calendar.searching = false;
    if (day) calendar.date = fromIso(day);
    openSection("calendar");
    void attempt(async () => {
      if (kind === "day") return;
      await refreshCalendar();
      if (kind === "newEvent") return edit(newEvent());
      // The calendar itself may still be loading.
      const [from, to] = [calendar.date, addDays(calendar.date, 1)];
      const events = await api.events(
        toSeconds(from),
        toSeconds(to),
        toIso(from),
        toIso(to),
      );
      const event = events.find((item) => item.id === id);
      if (!event) return explainHidden();
      const at = { clientX: window.innerWidth / 2, clientY: 120 };
      openPopover(event, at);
    });
    return;
  }
  if (["mail", "message", "reply"].includes(kind)) {
    openSection("mail");
    if (accountId !== undefined && threadId !== undefined)
      void openFromInbox(
        { accountId, threadId },
        kind === "reply" ? id : undefined,
      );
    return;
  }
  openSection("tasks");
  void attempt(async () => {
    await refreshTasks();
    if (kind === "task") {
      const task = tasks.items.find((item) => item.id === id);
      if (!task) return explainHidden();
      tasks.editing = { ...task };
      return;
    }
    const list = tasks.lists.find((item) => item.id === id);
    if (list && !list.visible && kind === "tasks") explainHidden();
    tasks.only = list?.visible ? list.id : undefined;
    if (kind !== "newTask") return;
    if (list) tasks.editing = newTask(list.id, "");
    else createTask();
  });
}
