<script lang="ts">
  import * as api from '../lib/api'
  import { account, accountTitle, app, attempt, mailAccounts, type SettingsPage, type SwipeAction, hasDrawer } from '../lib/app.svelte'
  import { fromSeconds } from '../lib/dates'
  import Dialog from '../lib/Dialog.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { formatDate, t } from '../lib/i18n'
  import { SWIPES } from '../mail/actions'
  import ReminderList from '../calendar/ReminderList.svelte'
  import { reminderText } from '../calendar/reminders'
  import { contacts, editable } from '../contacts/contacts.svelte'
  import Icon from '../lib/Icon.svelte'
  import TimePicker from '../lib/TimePicker.svelte'
  import Accounts from './Accounts.svelte'
  import Transfer from './Transfer.svelte'

  const SECTIONS = [
    { id: 'general', icon: 'settings', label: 'settings.general' },
    { id: 'accounts', icon: 'people', label: 'settings.accounts' },
    { id: 'mail', icon: 'mail', label: 'section.mail' },
    { id: 'calendar', icon: 'calendar', label: 'settings.calendarAndTasks' },
    { id: 'contacts', icon: 'contacts', label: 'section.contacts' },
  ] as const

  let { page: shown }: { page: SettingsPage } = $props()

  const TASK_MINUTES = [0, 5, 10, 15, 30, 60, 120, 1440]
  const UNDO_SECONDS = [0, 5, 10, 20, 30]
  const swipes = Object.keys(SWIPES) as SwipeAction[]
  const close = () => (app.settings = undefined)

  let runs = $state<api.SyncRun[]>([])
  let background = $state<api.AppSettings>()
  const anyNotice = $derived(
    background?.notifications || (background?.reminders && app.info?.desktop === false),
  )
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
      if (!background) return
      await api.setAppSettings($state.snapshot(background))
      app.remindAt = background.remindAt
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

<Dialog label={t('settings.title')} width={760} onclose={close}>
  <header>
    <h2>{t('settings.title')}</h2>
    <IconButton icon="close" label={t('action.close')} onclick={close} />
  </header>

  <div class="body">
  <div class="tabs" role="tablist" aria-label={t('settings.title')}>
    {#each SECTIONS as section (section.id)}
      <button
        type="button"
        role="tab"
        id={`settings-${section.id}`}
        aria-selected={shown === section.id}
        aria-controls="settings-page"
        onclick={() => (app.settings = section.id)}
      >
        <Icon name={section.icon} size={20} /><span>{t(section.label)}</span>
      </button>
    {/each}
  </div>

  <div class="page" id="settings-page" role="tabpanel" aria-labelledby={`settings-${shown}`}>
  {#if shown === 'general'}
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
  {#if background}
    <section>
      <h3>{t('reminder.title')}</h3>
      {#if anyNotice && access && !access.notifications}
        <div class="row">
          <span>{t('settings.notAllowed')}</span>
          <button type="button" class="button filled" onclick={() => allow('notifications')}>
            {t('settings.allow')}
          </button>
        </div>
      {/if}
      {#if anyNotice && access && !access.battery}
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
          disabled={!anyNotice}
          bind:checked={background.quietHours}
          onchange={saveBackground}
        />
      </label>
      {#if anyNotice && background.quietHours}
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
    </section>
    {#if app.info?.desktop}
      <section>
        <h3>{t('settings.background')}</h3>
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
      </section>
    {/if}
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
  {:else if shown === 'accounts'}
  <Accounts />
  {:else if shown === 'mail'}
  {#if background}
    <section>
      <h3>{t('reminder.title')}</h3>
        <label class="row">
          <span>{t('settings.notifications')}</span>
          <input
            type="checkbox"
            role="switch"
            bind:checked={background.notifications}
            onchange={saveBackground}
          />
        </label>
    </section>
  {/if}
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
    <h3>{t('settings.sending')}</h3>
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
  {:else if shown === 'calendar'}
  {#if background}
    <section>
      <h3>{t('reminder.title')}</h3>
      {#if app.info?.desktop}
        <p class="help">{t('settings.onlyAndroid')}</p>
      {:else}
        <label class="row">
          <span>{t('settings.reminders')}</span>
          <input
            type="checkbox"
            role="switch"
            bind:checked={background.reminders}
            onchange={saveBackground}
          />
        </label>
      {/if}
      <div class="row">
        <span>{t('settings.remindAt')}</span>
        <TimePicker
          chip
          label={t('settings.remindAt')}
          value={background.remindAt}
          onchange={(time) => {
            if (background) background.remindAt = time
            void saveBackground()
          }}
        />
      </div>
    </section>
  {/if}
  <section>
    <h3>{t('settings.newEvents')}</h3>
    <div class="field">
      <span>{t('settings.timedReminders')}</span>
      <ReminderList
        isDay={false}
        reminders={app.prefs.timedReminders}
        onchange={(reminders) => (app.prefs.timedReminders = reminders)}
      />
    </div>
    <div class="field">
      <span>{t('settings.dayReminders')}</span>
      <ReminderList
        isDay
        reminders={app.prefs.dayReminders}
        onchange={(reminders) => (app.prefs.dayReminders = reminders)}
      />
    </div>
  </section>
  <section>
    <h3>{t('settings.tasks')}</h3>
    {#if background}
      <label class="row">
        <span>{t('settings.taskReminder')}</span>
        <select bind:value={background.taskMinutes} onchange={saveBackground}>
          {#each TASK_MINUTES as minutes (minutes)}
            <option value={minutes}>
              {minutes ? reminderText(minutes, false, app.remindAt) : t('settings.taskOnTime')}
            </option>
          {/each}
        </select>
      </label>
    {/if}
    <label class="row">
      <span>{t('settings.tasksInCalendar')}</span>
      <input type="checkbox" role="switch" bind:checked={app.prefs.tasksInCalendar} />
    </label>
  </section>
  {:else}
  <section>
    {@render choice(
      t('settings.contactsOrder'),
      app.prefs.contactsByFamilyName ? 'family' : 'given',
      [
        { value: 'given', label: t('settings.byGivenName') },
        { value: 'family', label: t('settings.byFamilyName') },
      ],
      (value) => (app.prefs.contactsByFamilyName = value === 'family'),
    )}
    {#if contacts.lists.length > 0}
      <label class="row">
        <span>{t('settings.contactsList')}</span>
        <select bind:value={app.prefs.contactsList}>
          <option value={0}>{t('settings.contactsListAuto')}</option>
          {#each editable() as list (list.id)}
            <option value={list.id}>{accountTitle(account(list.accountId))} · {list.name}</option>
          {/each}
        </select>
      </label>
    {/if}
  </section>
  {/if}
  </div>
  </div>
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

  .help {
    color: var(--text-2);
    font-size: 13px;
  }

  .body {
    display: grid;
    grid-template-columns: 184px minmax(0, 1fr);
    gap: 24px;
    margin-top: 12px;
  }

  .tabs {
    position: sticky;
    top: 20px;
    display: grid;
    gap: 4px;
    align-self: start;
  }

  .tabs button {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
    padding: 0 14px;
    border-radius: 22px;
    color: var(--text-2);
    font-weight: 550;
    text-align: start;
  }

  .tabs button:hover {
    background: var(--hover);
  }

  .tabs button[aria-selected='true'] {
    background: color-mix(in srgb, var(--primary) 16%, transparent);
    color: var(--primary);
  }

  .page {
    min-height: min(480px, 60vh);
  }

  .page > :global(section:first-child) {
    padding-top: 0;
  }

  select {
    max-width: 100%;
  }

  @media (max-width: 640px) {
    .body {
      grid-template-columns: minmax(0, 1fr);
      gap: 16px;
    }

    .tabs {
      top: 0;
      z-index: 1;
      grid-template-columns: repeat(5, minmax(0, 1fr));
      margin: 0 -8px;
      padding: 4px 0;
      background: var(--surface-raised);
    }

    .tabs button {
      flex-direction: column;
      justify-content: flex-start;
      gap: 4px;
      padding: 8px 2px;
      border-radius: 14px;
      font-size: 12px;
      line-height: 1.2;
      text-align: center;
    }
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
