<script lang="ts">
  import { SERVICES, titleOf, type AccountKind, type Service } from '../lib/accounts'
  import * as api from '../lib/api'
  import { app, attempt, openSettings, problemText, reload } from '../lib/app.svelte'
  import ColorPicker from '../lib/ColorPicker.svelte'
  import { COLORS } from '../lib/colors'
  import Dialog from '../lib/Dialog.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t, type MessageKey } from '../lib/i18n'
  import AccountKinds from './AccountKinds.svelte'
  import Collections from './Collections.svelte'
  import GoogleSignIn from './GoogleSignIn.svelte'

  let { account, kind: firstKind }: { account?: api.Account; kind?: AccountKind } = $props()

  const DAYS: [number, MessageKey][] = [
    [30, 'account.month'],
    [90, 'account.quarter'],
    [365, 'account.year'],
    [3650, 'account.years'],
  ]
  const APPLE = 'https://account.apple.com'

  const freeColor = () =>
    COLORS.find((color) => app.accounts.every((other) => other.color !== color)) ?? '#0b57d0'

  // The dialog is made anew for each account.
  // svelte-ignore state_referenced_locally
  let kind = $state(account?.kind ?? firstKind ?? '')
  // svelte-ignore state_referenced_locally
  let form = $state({
    label: account?.label ?? '',
    name: account?.name ?? '',
    address: account?.address ?? '',
    color: account?.color ?? freeColor(),
    notify: account?.notify ?? true,
  })
  let password = $state('')
  let settings = $state<api.MailSettings>()
  let busy = $state<MessageKey>()
  let result = $state<api.AccountResult>()
  let plainConfirmed = $state(false)
  let removing = $state(false)

  // svelte-ignore state_referenced_locally
  if (kind === 'caldav' && !account) settings = blank()
  // svelte-ignore state_referenced_locally
  if (account) {
    const { id } = account
    void attempt(async () => (settings = await api.accountSettings(id)))
  }

  function blank(): api.MailSettings {
    const server = () => ({ host: '', port: 0, security: 'tls' as const, certificate: null })
    return { url: '', login: '', incoming: server(), outgoing: server(), days: 90 }
  }

  function choose(chosen: AccountKind) {
    kind = chosen
    settings = chosen === 'caldav' ? blank() : undefined
  }

  const isDemo = $derived(kind === 'demo')
  /** The account as it is now. The dialog was opened with an earlier state. */
  const current = $derived(app.accounts.find((other) => other.id === account?.id) ?? account)
  const isPlain = $derived(
    kind === 'caldav'
      ? settings?.url.trim().toLowerCase().startsWith('http://')
      : settings?.incoming.security === 'none' || settings?.outgoing.security === 'none',
  )
  const showServers = $derived(kind === 'imap' && settings !== undefined)
  const close = () => (app.accountOpen = undefined)

  async function submit() {
    if (busy) return
    result = undefined
    if (!settings) {
      busy = 'account.search'
      await attempt(async () => (settings = await api.discoverMail(kind, form.address.trim())))
      busy = undefined
      // The user should see where the password goes.
      if (kind === 'imap') return
    }
    const wanted = settings
    if (!wanted) return
    busy = 'account.check'
    await attempt(async () => {
      result = await api.saveAccount({
        id: account?.id ?? null,
        kind,
        ...form,
        address: form.address.trim(),
        label: form.label.trim(),
        // The core names an account of a CalDAV server.
        name: form.name.trim() || form.address.trim(),
        settings: $state.snapshot(wanted),
        password: password || null,
      })
      if (result.status !== 'saved') return
      close()
      await reload()
      if (!account) openSettings('accounts')
    })
    busy = undefined
  }

  /** After a sign-in in the browser. */
  async function finish() {
    close()
    await attempt(reload)
    if (!account) openSettings('accounts')
  }

  const switchService = (service: Service, on: boolean) =>
    attempt(async () => {
      if (!current) return
      try {
        await api.switchServices(current.id, {
          mail: current.mail === true,
          calendar: current.calendar === true,
          tasks: current.tasks === true,
          contacts: current.contacts === true,
          [service]: on,
        })
      } finally {
        await reload()
      }
    })

  /** Accepts exactly the certificate that the server has shown. */
  function trust(host: string, fingerprint: string) {
    if (settings && kind === 'caldav') settings.incoming.certificate = fingerprint
    else for (const server of settings ? [settings.incoming, settings.outgoing] : []) {
      // The other server of the same machine has most likely the same one. It is compared, too.
      const isSame = host.replace(/:\d+$/, '') === server.host
      if (`${server.host}:${server.port}` === host || (isSame && !server.certificate))
        server.certificate = fingerprint
    }
    void submit()
  }

  const show = (element: HTMLElement) => element.closest('form')?.scrollIntoView({ block: 'end' })

  async function remove() {
    if (!account) return
    const { id } = account
    await attempt(async () => {
      await api.removeAccount(id)
      close()
      await reload()
    })
  }
</script>

{#snippet serverFields(title: string, server: api.Server)}
  <fieldset>
    <legend>{title}</legend>
    <label class="field host">
      {t('account.host')}
      <input
        type="text"
        required
        autocapitalize="off"
        autocomplete="off"
        spellcheck="false"
        bind:value={server.host}
        oninput={() => (server.certificate = null)}
      />
    </label>
    <label class="field">
      {t('account.port')}
      <input type="number" required min="1" max="65535" bind:value={server.port} />
    </label>
    <label class="field">
      {t('account.security')}
      <select bind:value={server.security}>
        <option value="tls">{t('account.tls')}</option>
        <option value="startTls">{t('account.startTls')}</option>
        <option value="none">{t('account.none')}</option>
      </select>
    </label>
    {#if server.certificate}
      <p class="trusted">
        {t('account.trusted', { fingerprint: server.certificate.slice(0, 23) })}
        <button type="button" class="button text" onclick={() => (server.certificate = null)}
          >{t('account.untrust')}</button
        >
      </p>
    {/if}
  </fieldset>
{/snippet}

<Dialog label={t(account ? 'account.edit' : 'account.add')} width={520} onclose={close}>
  <header>
    <h2>{t(account ? 'account.edit' : 'account.add')}</h2>
    <IconButton icon="close" label={t('action.close')} onclick={close} />
  </header>

  {#if removing && account}
    <p>{t('account.removeConfirm', { address: account.address })}</p>
    <footer>
      <button type="button" class="button text" onclick={() => (removing = false)}
        >{t('action.cancel')}</button
      >
      <button type="button" class="button text danger" onclick={remove}>{t('account.remove')}</button>
    </footer>
  {:else if !kind}
    <div class="kinds"><AccountKinds onselect={choose} /></div>
  {:else if kind === 'google' && !account}
    <div class="kinds"><GoogleSignIn color={form.color} onsaved={finish} /></div>
  {:else}
    <!-- Outside the form, because its dialogs have forms of their own. -->
    <div class="overview">
      {#if current?.problem}
        <p class="problem">
          <Icon name="warning" size={20} /><span
            >{problemText(current.problem, kind)}
            {#if current.problem.startsWith('offline:')}<small
                >{t('problem.offlineDetail', { server: current.problem.slice(8) })}</small
              >{/if}</span
          >
        </p>
      {/if}
      {#if current}
        <section aria-label={t('account.services')}>
          {#each SERVICES as service (service)}
            {#if current[service] !== null || kind === 'google'}
              <label class="row service">
                <Icon name={service} size={20} />
                <span>
                  {t(`section.${service}`)}
                  {#if current[service] === null}<small>{t('google.notAllowed')}</small>{/if}
                </span>
                <input
                  type="checkbox"
                  role="switch"
                  disabled={current[service] === null}
                  checked={current[service] === true}
                  onchange={(event) => switchService(service, event.currentTarget.checked)}
                />
              </label>
              {#if service !== 'mail' && current[service] === true}
                <div class="collections"><Collections account={current} {service} /></div>
              {/if}
            {/if}
          {/each}
          {#if kind === 'google'}
            <GoogleSignIn account={current} color={form.color} onsaved={finish} />
          {/if}
        </section>
      {/if}
    </div>
    <form
      onsubmit={(event) => {
        event.preventDefault()
        void submit()
      }}
    >
      {#if !isDemo}
      <label class="field">
        {t('account.label')}
        <input
          type="text"
          placeholder={current ? titleOf({ ...current, label: '' }, app.accounts) : t('account.labelHint')}
          bind:value={form.label}
        />
      </label>
      {#if kind === 'caldav' && settings}
        <label class="field">
          {t('account.url')}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            type="text"
            inputmode="url"
            required
            autocapitalize="off"
            autocomplete="off"
            spellcheck="false"
            placeholder="https://radicale.example.com"
            autofocus={!account}
            bind:value={settings.url}
            oninput={() => settings && (settings.incoming.certificate = null)}
          />
        </label>
        <label class="field">
          {t('account.login')}
          <input
            type="text"
            required
            autocapitalize="off"
            autocomplete="off"
            spellcheck="false"
            bind:value={settings.login}
          />
        </label>
        {#if settings.incoming.certificate}
          <p class="trusted">
            {t('account.trusted', { fingerprint: settings.incoming.certificate.slice(0, 23) })}
            <button
              type="button"
              class="button text"
              onclick={() => settings && (settings.incoming.certificate = null)}
              >{t('account.untrust')}</button
            >
          </p>
        {/if}
      {:else}
      <label class="field">
        {t('account.address')}
        <!-- svelte-ignore a11y_autofocus -->
        <input
          type="email"
          required
          autocapitalize="off"
          autocomplete="off"
          spellcheck="false"
          disabled={account !== undefined}
          autofocus={!account}
          bind:value={form.address}
          oninput={() => (settings = undefined)}
        />
      </label>
      <label class="field">
        {t('account.name')}
        <input type="text" placeholder={t('account.nameHint')} bind:value={form.name} />
      </label>
      {/if}
      {#if kind === 'icloud' && !account}
        <p class="help">
          {t('account.appPasswordHelp')}
          <a href={APPLE} target="_blank" rel="noopener noreferrer">account.apple.com</a>
        </p>
      {/if}
      {#if kind !== 'google'}
      <label class="field">
        {t(kind === 'icloud' ? 'account.appPassword' : 'account.password')}
        <input
          type="password"
          required={!account}
          autocomplete="off"
          placeholder={account ? t('account.keepPassword') : ''}
          bind:value={password}
        />
      </label>
      {/if}

      {#if settings && showServers}
        {#if !account}<p class="help">{t('account.servers')}</p>{/if}
        <label class="field">
          {t('account.login')}
          <input
            type="text"
            required
            autocapitalize="off"
            autocomplete="off"
            spellcheck="false"
            bind:value={settings.login}
          />
        </label>
        {@render serverFields(t('account.incoming'), settings.incoming)}
        {@render serverFields(t('account.outgoing'), settings.outgoing)}
      {/if}
      {#if isPlain && (showServers || kind === 'caldav')}
        <div class="problem">
          <Icon name="warning" size={20} />
          <label>
            {t('account.plain')}
            <span class="confirm">
              <input type="checkbox" class="checkbox" required bind:checked={plainConfirmed} />
              {t('account.plainConfirm')}
            </span>
          </label>
        </div>
      {/if}

      {#if settings && kind !== 'caldav'}
        <label class="row">
          <span>{t('account.days')}</span>
          <select bind:value={settings.days}>
            {#each DAYS as [days, label] (days)}<option value={days}>{t(label)}</option>{/each}
          </select>
        </label>
      {/if}
      <div class="field">
        {t('account.color')}
        <div class="color"><ColorPicker bind:value={form.color} /></div>
      </div>
      {#if app.info?.desktop && kind !== 'caldav'}
        <label class="row">
          <span>{t('account.notify')}</span>
          <input type="checkbox" role="switch" bind:checked={form.notify} />
        </label>
      {/if}
      {/if}

      <!-- The answer must not stay hidden below the edge of a small window. -->
      {#if result?.status === 'certificate'}
        {const { host, fingerprint } = $derived(result)}
        <div class="problem" role="alert" {@attach show}>
          <Icon name="warning" size={20} />
          <div>
            <p>{t('account.certificate', { host })}</p>
            <code>{fingerprint}</code>
            <button type="button" class="button text" onclick={() => trust(host, fingerprint)}
              >{t('account.trust')}</button
            >
          </div>
        </div>
      {:else if result?.status === 'signIn' || result?.status === 'failed'}
        <p class="problem" role="alert" {@attach show}>
          <Icon name="warning" size={20} />
          <span
            >{t(result.status === 'signIn' ? 'account.signIn' : 'error.title', {
              reason: result.reason,
            })}</span
          >
        </p>
      {/if}

      {#if !isDemo}
      <footer>
        {#if account}
          <button type="button" class="button text danger" onclick={() => (removing = true)}
            >{t('account.remove')}</button
          >
        {/if}
        <span class="busy" role="status">{busy ? t(busy) : ''}</span>
        <button type="submit" class="button filled" disabled={busy !== undefined}>
          {t(settings || kind === 'icloud' ? (account ? 'action.save' : 'account.add') : 'account.continue')}
        </button>
      </footer>
      {/if}
    </form>
  {/if}
</Dialog>

<style>
  header,
  footer,
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px 16px;
  }

  h2 {
    font-size: 22px;
  }

  form,
  .overview,
  .kinds {
    display: grid;
    gap: 12px;
    padding-top: 12px;
  }

  /* A dialog has the usual color of a card already. */
  .kinds {
    --card: var(--surface-2);
  }

  section {
    padding: 6px 14px;
    border-radius: 16px;
    background: var(--surface-2);
  }

  .collections {
    margin: 0 0 8px;
    padding: 0 0 2px 34px;
    border-bottom: 1px solid var(--outline-variant);
  }

  .collections:last-child {
    border-bottom: 0;
  }

  .overview:empty {
    display: none;
  }

  .service {
    justify-content: flex-start;
    gap: 14px;
  }

  .service > span {
    flex: 1;
    font-weight: 550;
  }

  .service small {
    display: block;
    color: var(--text-2);
    font-weight: 400;
    font-size: 12px;
  }

  .help {
    color: var(--text-2);
    font-size: 13px;
  }

  .help a {
    color: var(--primary);
  }

  .row {
    min-height: 40px;
  }

  .row select {
    height: 36px;
    padding: 0 10px;
    border: 1px solid var(--outline);
    border-radius: 10px;
    background: var(--surface-raised);
  }

  fieldset {
    display: grid;
    grid-template-columns: 1fr 84px 140px;
    gap: 4px 10px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0 0 4px;
    font-weight: 600;
  }

  .trusted {
    grid-column: 1 / -1;
    color: var(--text-2);
    font-size: 12px;
  }

  .color {
    padding: 6px 4px;
    color: var(--text);
    font-size: 14px;
  }

  .problem {
    display: flex;
    gap: 12px;
    padding: 12px 16px;
    border-radius: 16px;
    background: var(--surface-4);
  }

  .problem small {
    display: block;
    color: var(--text-2);
    font-size: 12px;
  }

  .problem > :global(svg) {
    flex: none;
    color: var(--danger);
  }

  .problem > :global(:not(svg)) {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .confirm {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-top: 8px;
    font-weight: 550;
  }

  code {
    display: block;
    margin: 8px 0 4px;
    font-size: 12px;
    user-select: text;
    -webkit-user-select: text;
  }

  /* The state of the check stays visible in a small window. */
  form footer {
    position: sticky;
    bottom: 0;
    z-index: 1;
    margin-bottom: -20px;
    padding: 10px 0 20px;
    background: var(--surface-raised);
  }

  .busy {
    flex: 1;
    color: var(--text-2);
    text-align: end;
  }

  @media (max-width: 560px) {
    fieldset {
      grid-template-columns: 1fr 1fr;
    }

    .host {
      grid-column: 1 / -1;
    }
  }
</style>
