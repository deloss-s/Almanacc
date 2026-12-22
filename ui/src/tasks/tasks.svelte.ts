import * as api from "../lib/api";
import { attempt, showSnackbar } from "../lib/app.svelte";
import { t } from "../lib/i18n";

export const tasks = $state({
  lists: [] as api.TaskList[],
  items: [] as api.Task[],
  editing: undefined as api.Task | undefined,
});

export async function refreshTasks() {
  const [lists, items] = await Promise.all([api.taskLists(), api.tasks()]);
  tasks.lists = lists;
  tasks.items = items;
}

export const tasksOn = (iso: string) =>
  tasks.items.filter((task) => task.dueDate === iso);

export const saveTask = (task: api.Task) =>
  attempt(async () => {
    await api.saveTask($state.snapshot(task));
    tasks.editing = undefined;
    await refreshTasks();
  });

export const toggleTask = (task: api.Task) =>
  saveTask({ ...task, completed: !task.completed });

export function newTask(listId: number, title: string): api.Task {
  return {
    id: null,
    listId,
    title,
    notes: "",
    dueDate: null,
    completed: false,
  };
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
