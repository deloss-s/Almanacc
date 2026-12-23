import * as api from "../lib/api";
import { account, attempt, showSnackbar } from "../lib/app.svelte";
import { fromIso, toClock, toIso } from "../lib/dates";
import { clockText, formats, t } from "../lib/i18n";
import type { MenuItem } from "../lib/Menu.svelte";

export const tasks = $state({
  lists: [] as api.TaskList[],
  items: [] as api.Task[],
  editing: undefined as api.Task | undefined,
  /** The list that the tasks screen shows alone. */
  only: undefined as number | undefined,
});

export async function refreshTasks() {
  const [lists, items] = await Promise.all([api.taskLists(), api.tasks()]);
  tasks.lists = lists;
  tasks.items = items;
}

/** The tasks that the calendar shows on a day. They are hidden together with their account. */
export const tasksOn = (iso: string) =>
  tasks.items.filter((task) => {
    if (task.dueDate !== iso) return false;
    const list = tasks.lists.find((item) => item.id === task.listId);
    return list && account(list.accountId)?.calendarsVisible;
  });

/** When a task is due: "Today, 6:30 PM". */
export function dueText(
  task: Pick<api.Task, "dueDate" | "dueTime">,
  long = false,
): string {
  const { dueDate, dueTime } = task;
  if (!dueDate) return "";
  const day = fromIso(dueDate);
  const isToday = !long && dueDate === toIso(new Date());
  const text = isToday
    ? t("date.today")
    : long
      ? formats.fullDay(day)
      : formats.day(day);
  return dueTime ? `${text}, ${clockText(dueTime)}` : text;
}

/** Whether an open task should be done by now. Without a time it has the whole day. */
export function isOverdue(task: api.Task, now = new Date()): boolean {
  if (task.completed || !task.dueDate) return false;
  const today = toIso(now);
  if (task.dueDate !== today) return task.dueDate < today;
  return task.dueTime !== null && task.dueTime < toClock(now);
}

export const saveTask = (task: api.Task) =>
  attempt(async () => {
    await api.saveTask($state.snapshot(task));
    tasks.editing = undefined;
    await refreshTasks();
  });

export const toggleTask = (task: api.Task) =>
  saveTask({ ...task, completed: !task.completed });

export const taskMenu = (task: api.Task): MenuItem[] => [
  {
    icon: task.completed ? "circle" : "done",
    label: t(task.completed ? "tasks.reopen" : "tasks.complete"),
    run: () => toggleTask(task),
  },
  {
    icon: "edit",
    label: t("action.edit"),
    run: () => (tasks.editing = { ...task }),
  },
  {
    icon: "copy",
    label: t("action.duplicate"),
    run: () => (tasks.editing = { ...task, id: null }),
  },
  { icon: "trash", label: t("action.delete"), run: () => removeTask(task) },
];

export function newTask(listId: number, title: string): api.Task {
  return {
    id: null,
    listId,
    title,
    notes: "",
    dueDate: null,
    dueTime: null,
    completed: false,
  };
}

/** Opens the editor with an empty task. */
export function createTask(dueDate: string | null = null) {
  const visible = tasks.lists.filter((list) => list.visible);
  const list =
    visible.find((item) => item.id === tasks.only) ??
    visible[0] ??
    tasks.lists[0];
  if (list) tasks.editing = { ...newTask(list.id, ""), dueDate };
  else showSnackbar({ text: t("tasks.noLists") });
}

export async function removeTask(task: api.Task) {
  const { id } = task;
  if (id === null) return;
  const copy = $state.snapshot(task);
  await attempt(async () => {
    await api.deleteTask(id);
    tasks.editing = undefined;
    await refreshTasks();
    showSnackbar({
      text: t("tasks.deleted"),
      action: { label: t("action.undo"), run: () => saveTask(copy) },
    });
  });
}
