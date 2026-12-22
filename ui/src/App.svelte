<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import CalendarSection from './calendar/CalendarSection.svelte'
  import { calendar, edit, goToday, move, newEvent } from './calendar/calendar.svelte'
  import * as api from './lib/api'
  import { app, attempt, loadApp, openSection, reload, type CalendarView } from './lib/app.svelte'
  import { t } from './lib/i18n'
  import { threadActions } from './mail/actions'
  import Composer from './mail/Composer.svelte'
  import { answerOpen, compose, key, mail, open, refresh, step, targets, type ReplyKind } from './mail/mail.svelte'
  import MailSection from './mail/MailSection.svelte'
  import Mark from './shell/Mark.svelte'
  import Rail from './shell/Rail.svelte'
  import Settings from './shell/Settings.svelte'
  import Shortcuts from './shell/Shortcuts.svelte'
  import SidePanel from './shell/SidePanel.svelte'
  import Snackbar from './shell/Snackbar.svelte'
  import TaskEditor from './tasks/TaskEditor.svelte'
  import { refreshTasks, tasks } from './tasks/tasks.svelte'
  import TasksPanel from './tasks/TasksPanel.svelte'

  /** The tasks have a screen of their own only on a phone. */
  const section = $derived(
    app.prefs.section === 'tasks' && !app.narrow ? 'calendar' : app.prefs.section,
  )
  const theme = $derived(
    app.prefs.theme === 'system' ? (app.systemDark ? 'dark' : 'light') : app.prefs.theme,
  )

  $effect(() => {
    document.documentElement.dataset.theme = theme
    // Only the Android app has this object.
    window.almanaccTheme?.setDark(theme === 'dark')
  })

  let loaded = false
  onMount(() => void attempt(loadApp).then((done) => (loaded = done)))

  $effect(() => {
    const state = JSON.stringify(app.prefs)
    if (!loaded) return
    const timer = setTimeout(() => void attempt(() => api.setUiState(state)), 300)
    return () => clearTimeout(timer)
  })

  // Mail and tasks also show outside their own screens: in the rail and in the calendar.
  $effect(() => {
    void app.revision
    if (!app.info?.demoMode) return
    untrack(() => {
      void attempt(refresh)
      void attempt(refreshTasks)
    })
  })

  const startDemo = () =>
    attempt(async () => {
      await api.setDemoMode(true)
      await reload()
    })

  const act = (id: string) => () => {
    const threads = targets()
    if (threads.length > 0 && (mail.mailbox !== 'drafts' || mail.query))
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
    '1': () => openSection('mail'),
    '2': () => openSection('calendar'),
    '/': () => document.querySelector<HTMLInputElement>('[data-search]')?.focus(),
    '[': () => (app.prefs.panelOpen = !app.prefs.panelOpen),
    ',': () => (app.settingsOpen = true),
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
    Escape: () => (mail.checked.length > 0 ? (mail.checked = []) : void open(undefined)),
  }
  const inCalendar: Record<string, () => unknown> = {
    n: () => edit(newEvent()),
    t: goToday,
    ArrowLeft: () => move(-1),
    ArrowRight: () => move(1),
    d: view('day'),
    w: view('week'),
    m: view('month'),
    a: view('agenda'),
    k: () => (app.prefs.tasksOpen = !app.prefs.tasksOpen),
    Escape: () => (calendar.query = ''),
  }

  function onkeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement
    if (event.metaKey || event.ctrlKey || event.altKey || !app.info?.demoMode) return
    if (target.closest('input, textarea, select, [contenteditable], [role=separator], dialog')) return
    const action =
      anywhere[event.key] ?? (section === 'mail' ? inMail : inCalendar)[event.key]
    if (!action) return
    event.preventDefault()
    action()
  }

  // Background sync may have added mail while the app was hidden.
  function onvisibilitychange() {
    if (!document.hidden) app.revision += 1
  }
</script>

<svelte:window {onkeydown} />
<svelte:document {onvisibilitychange} />

{#if app.info && !app.info.demoMode}
  <main class="welcome">
    <Mark size={88} />
    <h1>Almana<b>cc</b></h1>
    <h2>{t('welcome.title')}</h2>
    <p>{t('welcome.text')}</p>
    <button type="button" class="button filled" onclick={startDemo}>{t('welcome.demo')}</button>
  </main>
{:else if app.info}
  <div class="app">
    <Rail />
    {#if section === 'mail'}
      <MailSection />
    {:else if section === 'calendar'}
      <CalendarSection />
    {:else}
      <SidePanel label={t('panel.toggle')}><span></span></SidePanel>
      <main class="section tasks"><TasksPanel /></main>
    {/if}
  </div>
  {#if mail.composer}
    {#key mail.composer}<Composer draft={mail.composer} />{/key}
  {/if}
  {#if tasks.editing}<TaskEditor task={tasks.editing} />{/if}
  {#if app.settingsOpen}<Settings />{/if}
  {#if app.shortcutsOpen}<Shortcuts />{/if}
{/if}
<Snackbar />

<style>
  .app {
    display: flex;
    height: 100%;
    padding: 0 12px 12px 0;
  }

  .app :global(> .section) {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .app :global(.topbar) {
    display: flex;
    flex: none;
    align-items: center;
    gap: 12px;
    height: 72px;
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

  .welcome {
    display: grid;
    place-content: center;
    justify-items: center;
    height: 100%;
    padding: 24px;
    text-align: center;
  }

  .welcome h1 {
    margin: 20px 0 32px;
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

  .welcome p {
    max-width: 380px;
    margin: 8px 0 24px;
    color: var(--text-2);
  }

  @media (max-width: 720px) {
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
