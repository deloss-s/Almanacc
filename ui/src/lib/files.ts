import type { Imported } from "./api";
import { app, attempt, showSnackbar } from "./app.svelte";
import { decode } from "./decode";
import { t } from "./i18n";

/** Lets the user choose files. `types` is a list such as ".ics,text/calendar". */
export function chooseFiles(types: string, use: (files: File[]) => unknown) {
  const input = document.createElement("input");
  input.type = "file";
  input.multiple = true;
  input.hidden = true;
  // Android greys out files whose type it does not know, so there every file can be chosen.
  if (app.info?.desktop) input.accept = types;
  input.onchange = () => {
    input.remove();
    use([...(input.files ?? [])]);
  };
  input.oncancel = () => input.remove();
  document.body.append(input);
  input.click();
}

/** Imports files one after another and tells what came of them. */
export const importFiles = (
  name: string,
  files: File[],
  run: (text: string) => Promise<Imported>,
  refresh: () => Promise<void>,
) =>
  attempt(async () => {
    showSnackbar({ text: t("import.running", { name }) }, 3600);
    let [added, skipped] = [0, 0];
    try {
      for (const file of files) {
        const result = await run(
          decode(await file.arrayBuffer(), navigator.language),
        );
        added += result.added;
        skipped += result.skipped;
      }
    } finally {
      await refresh();
    }
    showSnackbar({
      text: t(skipped > 0 ? "import.doneSome" : "import.done", {
        added,
        skipped,
      }),
    });
  });
