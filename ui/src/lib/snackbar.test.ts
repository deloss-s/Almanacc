import { expect, test, vi } from "vitest";

test("the button of the snackbar hides it and runs its action", async () => {
  const matchMedia = () => ({
    matches: false,
    addEventListener: () => undefined,
  });
  vi.stubGlobal("window", { matchMedia });
  const { app, runSnackbarAction, showSnackbar } = await import("./app.svelte");
  const run = vi.fn(() => expect(app.snackbar).toBeUndefined());
  showSnackbar({ text: "Sending…", action: { label: "Undo", run } });
  runSnackbarAction();
  expect(run).toHaveBeenCalledOnce();
});
