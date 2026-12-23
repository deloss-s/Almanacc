<script lang="ts">
  import * as api from '../lib/api'
  import { app, attempt, mailAccounts, type SwipeAction, hasDrawer } from '../lib/app.svelte'
  import { fromSeconds } from '../lib/dates'
  import Dialog from '../lib/Dialog.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { formatDate, t } from '../lib/i18n'
  import { SWIPES } from '../mail/actions'
  import Transfer from './Transfer.svelte'

  const UNDO_SECONDS = [0, 5, 10, 20, 30]
  const swipes = Object.keys(SWIPES) as SwipeAction[]
  const close = () => (app.settingsOpen = false)

  let runs = $state<api.SyncRun[]>([])
  let background = $state<api.AppSettings>()
  let atLogin = $state(false)
  /** What Android allows. */
  let access = $state<api.Access>()

  void attempt(async () => {
    runs = await api.syncRuns(5)
    background = await api.appSettings()
    access = await api.backgroundAccess()
    if (!app.info?.desktop) return
    atLogin = await api.launchAtLogin()
  })

  const saveBackground = () =>
    attempt(async () => {
      if (background) await api.setAppSettings($state.snapshot(background))
    })

  const allow = (what: 'notifications' | 'battery') =>
    attempt(async () => {
      access = await api.backgroundAccess(what)
    })

  const saveLogin = () =>
    attempt(async () => {
      try {
        await api.setLaunchAtLogin(atLogin)
      } finally {
        atLogin = await api.launchAtLogin()
      }
    })
</script>

<!-- The user may come back from the settings of the system. -->
<svelte:document
  onvisibilitychange={() =>
    document.visibilityState === 'visible' &&
    void attempt(async () => (access = await api.backgroundAccess()))}
/>

{#snippet choice(
  label: string,
  value: string,
  options: { value: string; label: string }[],
  select: (value: string) => void,
)}
  <div class="row">
    <span>{label}</span>
    <div class="segments" role="group" aria-label={label}>
      {#each options as option (option.value)}
        <button
          type="button"
          aria-pressed={value === option.value}
          onclick={() => select(option.value)}>{option.label}</button
        >
      {/each}
    </div>
  </div>
{/snippet}

<Dialog label={t('settings.title')} width={620} onclose={close}>
  <header>
    <h2>{t('settings.title')}</h2>
    <IconButton icon="close" label={t('action.close')} onclick={close} />
  </header>

  <section>
    <h3>{t('settings.appearance')}</h3>
    {@render choice(
      t('settings.theme'),
      app.prefs.theme,
      [
        { value: 'system', label: t('settings.system') },
        { value: 'light', label: t('settings.light') },
        { value: 'dark', label: t('settings.dark') },
      ],
      (value) => (app.prefs.theme = value as typeof app.prefs.theme),
    )}
    {@render choice(
      t('settings.density'),
      app.prefs.density,
      [
        { value: 'comfortable', label: t('settings.comfortable') },
        { value: 'compact', label: t('settings.compact') },
      ],
      (value) => (app.prefs.density = value as typeof app.prefs.density),
    )}
  </section>

  {#if hasDrawer()}
    <section>
      <h3>{t('settings.swipes')}</h3>
      <label class="row">
        <span>{t('settings.swipeRight')}</span>
        <select bind:value={app.prefs.swipeRight}>
          {#each swipes as swipe (swipe)}
            <option value={swipe}>{t(SWIPES[swipe].label)}</option>
          {/each}
        </select>
      </label>
      <label class="row">
        <span>{t('settings.swipeLeft')}</span>
        <select bind:value={app.prefs.swipeLeft}>
          {#each swipes as swipe (swipe)}
            <option value={swipe}>{t(SWIPES[swipe].label)}</option>
          {/each}
        </select>
      </label>
    </section>
  {/if}

  <section>
    <h3>{t('section.mail')}</h3>
    <label class="row">
      <span>{t('settings.undoSend')}</span>
      <select bind:value={app.prefs.undoSendSeconds}>
        {#each UNDO_SECONDS as seconds (seconds)}
          <option value={seconds}>
            {seconds ? t('settings.seconds', { count: seconds }) : t('settings.off')}
          </option>
        {/each}
      </select>
    </label>
    {#each mailAccounts() as account (account.id)}
      <label class="field">
        {t('settings.signature', { address: account.address })}
        <textarea rows="2" bind:value={app.prefs.signatures[account.address]}></textarea>
      </label>
    {/each}
  </section>

  {#if background}
    <section>
      <h3>{t('settings.background')}</h3>
      <label class="row">
        <span>{t('settings.notifications')}</span>
        <input
          type="checkbox"
          role="switch"
          bind:checked={background.notifications}
          onchange={saveBackground}
        />
      </label>
      {#if background.notifications && access && !access.notifications}
        <div class="row">
          <span>{t('settings.notAllowed')}</span>
          <button type="button" class="button filled" onclick={() => allow('notifications')}>
            {t('settings.allow')}
          </button>
        </div>
      {/if}
      {#if background.notifications && access && !access.battery}
        <div class="row">
          <span>{t('settings.battery')}</span>
          <button type="button" class="button text" onclick={() => allow('battery')}>
            {t('settings.allow')}
          </button>
        </div>
      {/if}
      <label class="row">
        <span>{t('settings.quiet')}</span>
        <input
          type="checkbox"
          role="switch"
          disabled={!background.notifications}
          bind:checked={background.quietHours}
          onchange={saveBackground}
        />
      </label>
      {#if background.notifications && background.quietHours}
        <div class="row times">
          <label>
            {t('settings.quietFrom')}
            <input type="time" required bind:value={background.quietFrom} onchange={saveBackground} />
          </label>
          <label>
            {t('settings.quietTo')}
            <input type="time" required bind:value={background.quietTo} onchange={saveBackground} />
          </label>
        </div>
      {/if}
      {#if app.info?.desktop}
        <label class="row">
          <span>{t('settings.keepRunning')}</span>
          <input
            type="checkbox"
            role="switch"
            bind:checked={background.keepRunning}
            onchange={saveBackground}
          />
        </label>
        <label class="row">
          <span>{t('settings.login')}</span>
          <input type="checkbox" role="switch" bind:checked={atLogin} onchange={saveLogin} />
        </label>
      {/if}
    </section>
  {/if}

  {#if app.info?.demoMode}
  <section>
    <h3>{t('section.calendar')}</h3>
    <label class="row">
      <span>{t('settings.tasksInCalendar')}</span>
      <input type="checkbox" role="switch" bind:checked={app.prefs.tasksInCalendar} />
    </label>
  </section>
  {/if}

  <Transfer />

  <section>
    <h3>{t('runs.title')}</h3>
    <ul>
      {#each runs as run (run.id)}
        <li>
          {formatDate(fromSeconds(run.startedAt))} · {t(
            run.trigger === 'app' ? 'runs.app' : 'runs.background',
          )}{run.uiStarted ? '' : `, ${t('runs.noUi')}`} · {run.error ??
            t('runs.added', { count: run.newMessages })}
        </li>
      {/each}
    </ul>
  </section>

  <footer>
    {app.info?.name}
    {app.info?.version}
    {#if !hasDrawer()}
      <button
        type="button"
        class="button text"
        onclick={() => {
          close()
          app.shortcutsOpen = true
        }}>{t('keys.title')}</button
      >
    {/if}
  </footer>
</Dialog>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h2 {
    font-size: 22px;
  }

  h3 {
    margin-bottom: 4px;
    color: var(--primary);
    font-weight: 600;
  }

  section {
    padding-top: 16px;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 16px;
    min-height: 44px;
  }

  .field {
    margin-top: 8px;
  }

  ul {
    color: var(--text-2);
    font-size: 13px;
  }

  .times {
    justify-content: flex-start;
  }

  [type='time'] {
    height: 36px;
    margin-left: 8px;
    padding: 0 10px;
    border: 1px solid var(--outline);
    border-radius: 10px;
    background: none;
  }

  select {
    height: 36px;
    padding: 0 10px;
    border: 1px solid var(--outline);
    border-radius: 10px;
    background: var(--surface-raised);
  }

  .segments {
    display: flex;
    padding: 3px;
    border-radius: 20px;
    background: var(--surface-4);
  }

  .segments button {
    height: 32px;
    padding: 0 14px;
    border-radius: 16px;
    color: var(--text-2);
    font-weight: 500;
    font-size: 13px;
  }

  .segments button[aria-pressed='true'] {
    background: var(--surface-1);
    color: var(--text);
    font-weight: 650;
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.2);
  }

  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 16px;
    color: var(--text-3);
  }
</style>
