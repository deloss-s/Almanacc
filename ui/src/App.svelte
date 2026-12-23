<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import CalendarSection from './calendar/CalendarSection.svelte'
  import { calendar, edit, goToday, newEvent } from './calendar/calendar.svelte'
  import { turnPage } from './calendar/gestures'
  import { contacts, editContact, newContact, refreshContacts, stepContact } from './contacts/contacts.svelte'
  import ContactEditor from './contacts/ContactEditor.svelte'
  import ContactsSection from './contacts/ContactsSection.svelte'
  import * as api from './lib/api'
  import { app, attempt, currentSection, loadApp, onHubEvent, openSection, openSettings, reload, sections, type CalendarView } from './lib/app.svelte'
  import { t } from './lib/i18n'
  import { threadActions } from './mail/actions'
  import Composer from './mail/Composer.svelte'
  import { answerOpen, compose, key, mail, open, refresh, step, targets } from './mail/mail.svelte'
  import type { ReplyKind } from './mail/people'
  import MailSection from './mail/MailSection.svelte'
  import AccountEditor from './shell/AccountEditor.svelte'
  import AccountKinds from './shell/AccountKinds.svelte'
  import Mark from './shell/Mark.svelte'
  import Menu from './lib/Menu.svelte'
  import { openTarget } from './shell/target'
  import Rail from './shell/Rail.svelte'
  import Settings from './shell/Settings.svelte'
  import Shortcuts from './shell/Shortcuts.svelte'
  import Snackbar from './shell/Snackbar.svelte'
  import Dialog from './lib/Dialog.svelte'
  import { chooseFiles } from './lib/files'
  import Transfer from './shell/Transfer.svelte'
  import TaskEditor from './tasks/TaskEditor.svelte'
  import { createTask, refreshTasks, tasks } from './tasks/tasks.svelte'
  import TasksSection from './tasks/TasksSection.svelte'

  const section = $derived(currentSection())
  const ready = $derived(app.info && (app.info.demoMode || app.accounts.length > 0))
  const theme = $derived(
    app.prefs.theme === 'system' ? (app.systemDark ? 'dark' : 'light') : app.prefs.theme,
  )

  $effect(() => {
    document.documentElement.dataset.theme = theme
    // Only the Android app has this object.
    window.almanaccAndroid?.setDark(theme === 'dark')
  })

  // The Android app asks again until the data is there.
  window.almanaccOpen = (target) => {
    if (ready) openTarget(target)
    return app.info !== undefined
  }

  /** The WebView's own menu has only "Reload", except where there is text to copy or to paste. */
  function oncontextmenu(event: MouseEvent) {
    const target = event.target as Element
    if (target.closest('input, textarea, [contenteditable]')) return
    if (!window.getSelection()?.isCollapsed) return
    event.preventDefault()
  }

  let loaded = false
  onMount(() => {
    void attempt(async () => {
      await api.watch(onHubEvent)
      await loadApp()
      loaded = true
    })
  })

  $effect(() => {
    const state = JSON.stringify(app.prefs)
    if (!loaded) return
    const timer = setTimeout(() => void attempt(() => api.setUiState(state)), 300)
    return () => clearTimeout(timer)
  })

  // Mail and tasks also show outside their own screens: in the rail and in the calendar. Contacts
  // are loaded once for all.
  $effect(() => {
    void app.revision
    if (!ready) return
    untrack(() => {
      void attempt(() => refresh())
      void attempt(refreshTasks)
      void attempt(refreshContacts)
    })
  })

  // On Android, new mail and reminders can be shown only if the user allows it. The app asks once.
  const wantsNews = $derived(ready && app.info?.desktop === false && app.accounts.length > 0)
  $effect(() => {
    if (wantsNews) void attempt(() => api.backgroundAccess('once'))
  })

  /** Settings of another device, to be imported on the first screen. */
  let settingsFile = $state<File>()

  const startDemo = () =>
    attempt(async () => {
      await api.setDemoMode(true)
      await reload()
    })

  const act = (id: string) => () => {
    const threads = targets()
    if (threads.length > 0 && (!['drafts', 'outbox'].includes(mail.mailbox) || mail.query))
      void threadActions(threads)
        .find((item) => item.id === id)
        ?.run()
  }
  const reply = (kind: ReplyKind) => () => answerOpen(kind)
  const view = (id: CalendarView) => () => (app.prefs.calendarView = id)

  function select() {
    if (!mail.open) return
    const id = key(mail.open)
    mail.checked = mail.checked.includes(id)
      ? mail.checked.filter((item) => item !== id)
      : [...mail.checked, id]
  }

  const anywhere: Record<string, () => unknown> = {
    '1': () => sections().mail && openSection('mail'),
    '2': () => sections().calendar && openSection('calendar'),
    '3': () => sections().tasks && openSection('tasks'),
    '4': () => sections().contacts && openSection('contacts'),
    '5': () => openSettings('accounts'),
    '/': () => {
      if (section === 'calendar') calendar.searching = true
      document.querySelector<HTMLInputElement>('[data-search]')?.focus()
    },
    '[': () => (app.prefs.panelOpen = !app.prefs.panelOpen),
    ',': () => openSettings(),
    '?': () => (app.shortcutsOpen = true),
  }
  const inMail: Record<string, () => unknown> = {
    c: compose,
    j: () => step(1),
    k: () => step(-1),
    x: select,
    r: reply('reply'),
    a: reply('replyAll'),
    f: reply('forward'),
    e: act('archive'),
    Delete: act('trash'),
    Backspace: act('trash'),
    s: act('star'),
    u: act('read'),
    Escape: () => {
      if (mail.full) mail.full = false
      else if (mail.checked.length > 0) mail.checked = []
      else void open(undefined)
    },
  }
  const inCalendar: Record<string, () => unknown> = {
    n: () => edit(newEvent()),
    t: goToday,
    ArrowLeft: () => turnPage(-1),
    ArrowRight: () => turnPage(1),
    d: view('day'),
    w: view('week'),
    m: view('month'),
    a: view('agenda'),
    k: () => sections().tasks && (app.prefs.tasksOpen = !app.prefs.tasksOpen),
    Escape: () => (calendar.query = ''),
  }

  const inTasks: Record<string, () => unknown> = {
    n: () => createTask(),
  }

  const inContacts: Record<string, () => unknown> = {
    n: () => editContact(newContact()),
    j: () => stepContact(1),
    k: () => stepContact(-1),
    Escape: () => (contacts.open = undefined),
  }

  function onkeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement
    if (event.metaKey || event.ctrlKey || event.altKey || !ready) return
    if (target.closest('input, textarea, select, [contenteditable], [role=separator], dialog')) return
    const here =
      (section &&
        { mail: inMail, calendar: inCalendar, tasks: inTasks, contacts: inContacts }[section]) ??
      {}
    const action = anywhere[event.key] ?? here[event.key]
    if (!action) return
    event.preventDefault()
    action()
  }

  // Background sync may have added mail while the app was hidden.
  function onvisibilitychange() {
    if (document.hidden) return
    app.revision += 1
    catchUp()
  }

  let lastCatchUp = 0
  /** Syncs when the user comes back or the network does, but not on every glance. */
  function catchUp(evenIfRecent = false) {
    if (!ready || app.info?.demoMode) return
    if (!evenIfRecent && Date.now() - lastCatchUp < 30_000) return
    lastCatchUp = Date.now()
    void api.syncNow(false)
  }
</script>

<svelte:window {onkeydown} onfocus={() => catchUp()} ononline={() => catchUp(true)} />
<svelte:document {onvisibilitychange} {oncontextmenu} />

{#if app.info && !ready}
  <main class="welcome">
    <Mark size={88} />
    <h1>Almana<b>cc</b></h1>
    <h2>{t('welcome.title')}</h2>
    {#if app.info.accountsSupported}
      <p>{t('welcome.text')}</p>
      <div class="kinds"><AccountKinds onselect={(kind) => (app.accountOpen = { kind })} /></div>
      <button
        type="button"
        class="button text"
        onclick={() => chooseFiles('.json,application/json', ([file]) => (settingsFile = file))}
        >{t('welcome.import')}</button
      >
      <button type="button" class="button text" onclick={startDemo}>{t('welcome.demo')}</button>
    {:else}
      <p>{t('welcome.unsupported')}</p>
      <button type="button" class="button filled" onclick={startDemo}>{t('welcome.demo')}</button>
    {/if}
  </main>
{:else if app.info}
  <div class="app">
    <Rail />
    {#if section === 'mail'}
      <MailSection />
    {:else if section === 'calendar'}
      <CalendarSection />
    {:else if section === 'contacts'}
      <ContactsSection />
    {:else if section === 'tasks'}
      <TasksSection />
    {:else}
      <main class="section nothing">
        <p>{t('account.allOff')}</p>
        <button type="button" class="button filled" onclick={() => openSettings('accounts')}>
          {t('settings.accounts')}
        </button>
      </main>
    {/if}
  </div>
  {#if mail.composer}
    {#key mail.composer}<Composer draft={mail.composer} />{/key}
  {/if}
  {#if tasks.editing}<TaskEditor task={tasks.editing} />{/if}
  {#if contacts.editing}
    {#key contacts.editing}<ContactEditor contact={contacts.editing} />{/key}
  {/if}
  {#if app.settings}<Settings page={app.settings} />{/if}
  {#if app.shortcutsOpen}<Shortcuts />{/if}
{/if}
{#if settingsFile}
  <Dialog label={t('transfer.title')} onclose={() => (settingsFile = undefined)}>
    <Transfer file={settingsFile} onclose={() => (settingsFile = undefined)} />
  </Dialog>
{/if}
{#if app.accountOpen}
  {#key app.accountOpen.account?.id}<AccountEditor {...app.accountOpen} />{/key}
{/if}
{#key app.menu}
  {#if app.menu}<Menu menu={app.menu} onclose={() => (app.menu = undefined)} />{/if}
{/key}
<Snackbar />

<style>
  .app {
    display: flex;
    height: 100%;
    /* Android reports the bars of the system. On a computer both are 0. */
    padding: var(--inset-top) 10px max(10px, var(--inset-bottom)) 0;
  }

  .app :global(> .section) {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  /* Another section, or something that covers a list, comes softly. */
  .app :global(> .section) {
    animation: appear 0.2s ease-out;
  }

  .app :global(.covers) {
    animation: come 0.26s var(--ease);
  }

  .app :global(.topbar) {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    height: 64px;
  }

  .app :global(.section > .content) {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .app :global(.floating) {
    position: absolute;
    right: 16px;
    bottom: 16px;
    z-index: 5;
  }

  .app > .nothing {
    align-items: center;
    justify-content: center;
    gap: 16px;
    padding: 24px;
    text-align: center;
  }

  .welcome {
    overflow-y: auto;
    display: grid;
    place-content: center;
    justify-items: center;
    height: 100%;
    padding: 24px;
    text-align: center;
  }

  .welcome h1 {
    margin: 14px 0 20px;
    font-weight: 500;
    font-size: 40px;
    letter-spacing: -0.02em;
  }

  .welcome b {
    color: var(--primary);
    font-weight: inherit;
  }

  .welcome h2 {
    font-size: 18px;
  }

  .welcome .text {
    margin-top: 8px;
  }

  .kinds {
    width: min(360px, 100%);
  }

  .welcome p {
    max-width: 380px;
    margin: 6px 0 18px;
    color: var(--text-2);
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .app {
      flex-direction: column-reverse;
      padding: 0;
    }

    .app :global(> .section) {
      min-height: 0;
      padding-top: var(--inset-top);
    }

    .app :global(.topbar) {
      height: 64px;
      padding: 0 12px;
    }

    .app :global(.surface) {
      border-radius: 24px 24px 0 0;
    }
  }
</style>
