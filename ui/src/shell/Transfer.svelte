<!-- Takes all settings and accounts to another device in one encrypted file. -->
<script lang="ts">
  import * as api from '../lib/api'
  import { app, loadApp, showSnackbar } from '../lib/app.svelte'
  import { chooseFiles, exportFile } from '../lib/files'
  import { t } from '../lib/i18n'

  interface Props {
    /** A file that is chosen already. */
    file?: File
    onclose?: () => void
  }

  let { file, onclose }: Props = $props()

  const SHORTEST = 10

  /** The chosen file, or `'export'` to make one. */
  // svelte-ignore state_referenced_locally
  let task = $state<File | 'export' | undefined>(file)
  let password = $state('')
  let repeated = $state('')
  let busy = $state(false)
  let problem = $state('')

  function start(next: File | 'export' | undefined) {
    task = next
    password = repeated = problem = ''
    if (!next) onclose?.()
  }

  async function submit() {
    if (!task || busy) return
    if (task === 'export' && password !== repeated) {
      problem = t('transfer.different')
      return
    }
    busy = true
    problem = ''
    try {
      if (task === 'export') {
        if ((await exportFile(() => api.exportSettings(password))) === null) {
          busy = false
          return
        }
      } else {
        const { added, skipped } = await api.importSettings(await task.text(), password)
        await loadApp()
        const text = t(skipped > 0 ? 'transfer.doneSome' : 'transfer.done', { added, skipped })
        showSnackbar({ text }, 10)
        app.settings = undefined
      }
      start(undefined)
    } catch (reason) {
      problem = String(reason)
    }
    busy = false
  }
</script>

<section>
  <h3>{t('transfer.title')}</h3>
  {#if app.info?.demoMode}
    <p class="help">{t('transfer.demo')}</p>
  {:else}
    <p class="help">{t('transfer.help')}</p>
    {#if task}
      <form
        onsubmit={(event) => {
          event.preventDefault()
          void submit()
        }}
      >
        <label class="field">
          {task === 'export'
            ? t('transfer.newPassword')
            : t('transfer.password', { name: task.name })}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            type="password"
            required
            autofocus
            minlength={task === 'export' ? SHORTEST : undefined}
            autocomplete="off"
            bind:value={password}
          />
        </label>
        {#if task === 'export'}
          <label class="field">
            {t('transfer.repeat')}
            <input type="password" required autocomplete="off" bind:value={repeated} />
          </label>
          <p class="help">{t('transfer.warning')}</p>
        {/if}
        {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
        <div class="buttons">
          <button type="button" class="button text" disabled={busy} onclick={() => start(undefined)}
            >{t('action.cancel')}</button
          >
          <button type="submit" class="button filled" disabled={busy}>
            {t(task === 'export' ? 'transfer.export' : 'transfer.import')}
          </button>
        </div>
      </form>
    {:else}
      <div class="buttons">
        <button
          type="button"
          class="button text"
          onclick={() => chooseFiles('.json,application/json', ([file]) => start(file))}
          >{t('transfer.import')}…</button
        >
        <button type="button" class="button text" onclick={() => start('export')}
          >{t('transfer.export')}…</button
        >
      </div>
    {/if}
  {/if}
</section>

<style>
  section {
    padding-top: 16px;
  }

  h3 {
    margin-bottom: 4px;
    color: var(--primary);
    font-weight: 600;
  }

  .help {
    color: var(--text-2);
    font-size: 13px;
  }

  .field {
    margin-top: 8px;
  }

  .problem {
    margin-top: 8px;
    color: var(--danger);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 8px;
  }
</style>
