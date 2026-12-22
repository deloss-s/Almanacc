<script lang="ts" module>
  import type { Account } from '../lib/api'

  /** What to do with a folder. `name` is the folder, or the one that a new folder comes into. */
  export interface FolderTask {
    kind: 'create' | 'rename' | 'delete'
    account: Account
    name: string
  }
</script>

<script lang="ts">
  import * as api from '../lib/api'
  import { accountTitle } from '../lib/app.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import { t } from '../lib/i18n'
  import { followFolder, mail } from './mail.svelte'

  let { task, onclose }: { task: FolderTask; onclose: () => void } = $props()

  // The dialog is made anew for each task.
  // svelte-ignore state_referenced_locally
  const { kind, account, name } = task
  let text = $state(kind === 'rename' ? name : name && `${name}/`)
  let busy = $state(false)
  let problem = $state('')

  const TITLES = {
    create: 'folder.create',
    rename: 'folder.rename',
    delete: 'folder.delete',
  } as const

  const hasInner =
    kind === 'delete' &&
    mail.folders.some(
      (folder) => folder.accountId === account.id && folder.name.startsWith(`${name}/`),
    )

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (busy) return
    busy = true
    problem = ''
    // The core tidies the name in the same way.
    const to = text
      .split('/')
      .map((level) => level.trim())
      .join('/')
    try {
      await api.changeFolder(
        account.id,
        kind === 'create' ? { kind, name: to } : kind === 'rename' ? { kind, name, to } : { kind, name },
      )
      onclose()
      if (kind !== 'create') followFolder(account.id, name, kind === 'rename' ? to : undefined)
    } catch (reason) {
      problem = String(reason)
    }
    busy = false
  }
</script>

<Dialog label={t(TITLES[kind])} onclose={() => !busy && onclose()} width={400}>
  <form onsubmit={submit}>
    <h2>{t(TITLES[kind])}</h2>
    {#if kind === 'delete'}
      <p>
        {t(account.kind === 'google' ? 'folder.deleteLabel' : 'folder.deleteText', { name })}
        {#if hasInner}{t('folder.innerStay')}{/if}
      </p>
    {:else}
      <label class="field">
        {t('folder.name', { account: accountTitle(account) })}
        <!-- svelte-ignore a11y_autofocus -->
        <input
          type="text"
          required
          autofocus
          autocomplete="off"
          maxlength="200"
          disabled={busy}
          bind:value={text}
        />
      </label>
      <p class="hint">{t('folder.hint')}</p>
    {/if}
    {#if problem}<p class="problem" role="alert">{t('error.title', { reason: problem })}</p>{/if}
    <footer>
      <button type="button" class="button text" disabled={busy} onclick={onclose}
        >{t('action.cancel')}</button
      >
      <button
        type="submit"
        class={['button', kind === 'delete' ? 'text danger' : 'filled']}
        disabled={busy}
        >{t(busy ? 'folder.busy' : kind === 'delete' ? 'action.delete' : 'action.save')}</button
      >
    </footer>
  </form>
</Dialog>

<style>
  form {
    display: grid;
    gap: 14px;
  }

  h2 {
    font-size: 20px;
  }

  p {
    overflow-wrap: anywhere;
  }

  .hint {
    color: var(--text-2);
    font-size: 12px;
  }

  .problem {
    color: var(--danger);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
