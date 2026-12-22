import type { Account, TaskList } from "../lib/api";
import { t } from "../lib/i18n";
import type { MenuItem } from "../lib/Menu.svelte";
import type { CollectionTask } from "../shell/CollectionDialog.svelte";

/** What can be done with a task list. */
export function listMenu(
  account: Account,
  item: TaskList,
  start: (task: CollectionTask) => void,
): MenuItem[] {
  return [
    {
      icon: "edit",
      label: t("list.edit"),
      run: () => start({ kind: "edit", account, of: "list", item }),
    },
    {
      icon: "add",
      label: t("list.create"),
      run: () => start({ kind: "create", account, of: "list" }),
    },
    {
      icon: "trash",
      label: t("list.delete"),
      run: () => start({ kind: "delete", account, of: "list", item }),
    },
  ];
}
