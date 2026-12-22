<script lang="ts">
  import { onDestroy } from 'svelte'
  import * as api from '../lib/api'
  import { app, attempt } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'

  interface Props {
    /** Set to sign in again. */
    account?: api.Account
    color: string
    onsaved: () => unknown
  }

  let { account, color, onsaved }: Props = $props()

  const GUIDE = 'https://github.com/deloss-s/Almanacc#3-google-setup'
  const CONSOLE = 'https://console.cloud.google.com/auth/clients'

  /** `undefined` until it is known. */
  let hasClient = $state<boolean>()
  let waiting = $state(false)
  let error = $state('')
  let input = $state<HTMLInputElement>()

  void attempt(async () => (hasClient = await api.hasGoogleClient()))
  onDestroy(() => {
    if (waiting) void api.cancelSignIn()
  })

  async function importClient(file: File | undefined) {
    if (!file) return
    error = ''
    try {
      await api.importGoogleClient(await file.text())
      hasClient = true
    } catch (reason) {
      error = String(reason)
    }
    // The same file can be chosen again after a correction.
    if (input) input.value = ''
  }

  async function signIn() {
    waiting = true
    error = ''
    const result = await api.signInGoogle(account?.id ?? null, color).catch((reason: unknown) => {
      error = String(reason)
      return null
    })
    waiting = false
    if (result !== null) await onsaved()
  }
</script>

<div class="google">
  <input
    bind:this={input}
    type="file"
    accept=".json,application/json"
    hidden
    onchange={(event) => importClient(event.currentTarget.files?.[0])}
  />
  {#if waiting}
    <p role="status">{t('google.waiting')}</p>
    <div class="actions">
      <button type="button" class="button text" onclick={() => api.cancelSignIn()}>
        {t('action.cancel')}
      </button>
    </div>
  {:else if hasClient === false}
    <p>{t('google.client')}</p>
    <p class="links">
      <a href={GUIDE} target="_blank" rel="noopener noreferrer">{t('google.guide')}</a>
      <a href={CONSOLE} target="_blank" rel="noopener noreferrer">{t('google.console')}</a>
    </p>
    <div class="actions">
      <button type="button" class="button filled" onclick={() => input?.click()}>
        {t('google.import')}
      </button>
    </div>
  {:else if hasClient}
    {#if !account}<p>{t('google.text')}</p>{/if}
    <div class="actions">
      {#if !account || account.problem}
        <button type="button" class="button text" onclick={() => input?.click()}>
          {t('google.otherClient')}
        </button>
      {/if}
      <button
        type="button"
        class={['button', account && !account.problem ? 'text' : 'filled']}
        onclick={signIn}>{t(account ? 'google.again' : 'google.signIn')}</button
      >
    </div>
  {/if}
  {#if error}
    <p class="error" role="alert"><Icon name="warning" size={20} /><span>{error}</span></p>
  {/if}
  {#if !account && !waiting && app.info?.desktop && hasClient}
    <p class="hint">{t('google.warning')}</p>
  {/if}
</div>

<style>
  .google {
    display: grid;
    gap: 10px;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
  }

  a {
    color: var(--primary);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }

  .hint {
    color: var(--text-2);
    font-size: 13px;
  }

  .error {
    display: flex;
    gap: 12px;
    padding: 10px 14px;
    border-radius: 14px;
    background: var(--surface-4);
    overflow-wrap: anywhere;
  }

  .error > :global(svg) {
    flex: none;
    color: var(--danger);
  }
</style>
