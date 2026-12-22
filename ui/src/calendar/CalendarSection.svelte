<script lang="ts">
  import { app, attempt, sections, type CalendarView, tasksApart } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t, type MessageKey } from '../lib/i18n'
  import Resizer from '../lib/Resizer.svelte'
  import SearchBar from '../shell/SearchBar.svelte'
  import TasksPanel from '../tasks/TasksPanel.svelte'
  import Agenda from './Agenda.svelte'
  import {
    calendar,
    edit,
    goToday,
    move,
    newEvent,
    refreshCalendar,
    title,
    visibleDays,
  } from './calendar.svelte'
  import CalendarPanel from './CalendarPanel.svelte'
  import EventEditor from './EventEditor.svelte'
  import EventPopover from './EventPopover.svelte'
  import MonthGrid from './MonthGrid.svelte'
  import TimeGrid from './TimeGrid.svelte'

  const hasTasks = $derived(sections().tasks)
  const days = $derived(visibleDays())
  const view = $derived(calendar.query.trim() ? 'agenda' : app.prefs.calendarView)
  const views: { id: CalendarView; label: MessageKey }[] = $derived([
    { id: 'day', label: 'calendar.day' },
    { id: 'week', label: app.narrow ? 'calendar.threeDays' : 'calendar.week' },
    { id: 'month', label: 'calendar.month' },
    { id: 'agenda', label: 'calendar.agenda' },
  ])

  /** Changes only with the days, not with the minute of the clock. */
  const range = $derived(`${days[0]?.getTime()} ${days.at(-1)?.getTime()} ${calendar.query}`)
  $effect(() => {
    void [range, app.revision]
    void attempt(refreshCalendar)
  })
</script>

{#snippet period()}
  {#if !calendar.query}
    <div class="period">
      <button type="button" class="button today" onclick={goToday}>{t('date.today')}</button>
      <IconButton icon="left" label={t('calendar.previous')} onclick={() => move(-1)} />
      <IconButton icon="right" label={t('calendar.next')} onclick={() => move(1)} />
    </div>
  {/if}
{/snippet}

<CalendarPanel />
<main class="section">
  <div class="topbar">
    <SearchBar
      label={t('calendar.search')}
      value={calendar.query}
      oninput={(text) => (calendar.query = text)}
    />
    {#if !app.narrow}
      {@render period()}
      <span class="space"></span>
      {#if hasTasks && !tasksApart()}
        <button
          type="button"
          class={['button', 'toggle', { on: app.prefs.tasksOpen }]}
          aria-pressed={app.prefs.tasksOpen}
          onclick={() => (app.prefs.tasksOpen = !app.prefs.tasksOpen)}
        >
          <Icon name={app.prefs.tasksOpen ? 'tasksFill' : 'tasks'} size={20} />
          {t('section.tasks')}
        </button>
      {/if}
    {/if}
  </div>
  <div class="content">
    <section class="surface calendar" aria-label={t('section.calendar')}>
      <header>
        <h1>{title()}</h1>
        {#if app.narrow}{@render period()}{/if}
        <span class="space"></span>
        {#if app.narrow}
          <select aria-label={t('calendar.view')} bind:value={app.prefs.calendarView}>
            {#each views as item (item.id)}<option value={item.id}>{t(item.label)}</option>{/each}
          </select>
        {:else}
          <div class="views" role="group" aria-label={t('calendar.view')}>
            {#each views as item (item.id)}
              <button
                type="button"
                aria-pressed={view === item.id}
                onclick={() => (app.prefs.calendarView = item.id)}>{t(item.label)}</button
              >
            {/each}
          </div>
        {/if}
      </header>
      <div class="view">
        {#if view === 'month'}
          <MonthGrid {days} />
        {:else if view === 'agenda'}
          <Agenda {days} />
        {:else}
          <TimeGrid {days} />
        {/if}
      </div>
    </section>
    {#if !tasksApart() && hasTasks && app.prefs.tasksOpen}
      <Resizer
        label={t('panel.resize')}
        bind:value={app.prefs.tasksWidth}
        min={240}
        max={420}
        reversed
      />
      <div class="tasks" style:width={`${app.prefs.tasksWidth}px`}><TasksPanel /></div>
    {/if}
  </div>
  {#if app.narrow}
    <button type="button" class="new-button floating" onclick={() => edit(newEvent())}>
      <Icon name="add" />
      {t('calendar.new')}
    </button>
  {/if}
</main>

{#if calendar.popover}<EventPopover popover={calendar.popover} />{/if}
{#if calendar.editing}<EventEditor event={calendar.editing} />{/if}

<style>
  .space {
    flex: 1;
  }

  .toggle {
    padding: 0 18px 0 14px;
    color: var(--text-2);
  }

  .toggle:hover {
    background: var(--hover);
  }

  .toggle.on {
    background: var(--selected);
    color: var(--selected-text);
  }

  .calendar {
    display: flex;
    flex: 1;
    flex-direction: column;
  }

  .tasks {
    flex: none;
    min-width: 0;
  }

  header {
    display: flex;
    align-items: center;
    height: 56px;
    padding: 0 12px 0 20px;
  }

  h1 {
    margin-right: 10px;
    overflow: hidden;
    font-weight: 500;
    font-size: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  h1::first-letter {
    text-transform: uppercase;
  }

  .period {
    display: flex;
    flex: none;
    align-items: center;
  }

  .today {
    height: 36px;
    margin-right: 4px;
    padding: 0 16px;
    background: var(--surface-3);
  }

  .today:hover {
    background: var(--surface-4);
  }

  .views {
    display: flex;
    flex: none;
    padding: 3px;
    border-radius: 20px;
    background: var(--surface-3);
  }

  .views button {
    height: 32px;
    padding: 0 14px;
    border-radius: 16px;
    color: var(--text-2);
    font-weight: 500;
    font-size: 13px;
  }

  .views button:hover {
    background: var(--hover);
  }

  .views button[aria-pressed='true'] {
    background: var(--surface-1);
    color: var(--text);
    font-weight: 650;
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.2);
  }

  select {
    height: 36px;
    padding: 0 8px 0 12px;
    border: 0;
    border-radius: 18px;
    background: var(--surface-3);
    font-weight: 550;
  }

  .view {
    flex: 1;
    min-height: 0;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    header {
      height: 56px;
      padding: 0 12px 0 16px;
    }

    h1 {
      margin-right: 0;
      font-size: 18px;
    }

    .today {
      order: 1;
      margin: 0 0 0 2px;
      padding: 0 12px;
    }
  }
</style>
