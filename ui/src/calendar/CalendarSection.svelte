<script lang="ts">
  import { app, attempt, sections, type CalendarView, tasksApart, hasDrawer } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t, type MessageKey } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import Menu from '../lib/Menu.svelte'
  import Resizer from '../lib/Resizer.svelte'
  import SearchBar from '../shell/SearchBar.svelte'
  import TasksPanel from '../tasks/TasksPanel.svelte'
  import Agenda from './Agenda.svelte'
  import {
    calendar,
    calendarView,
    create,
    goToday,
    move,
    refreshCalendar,
    title,
    visibleDays,
  } from './calendar.svelte'
  import CalendarPanel from './CalendarPanel.svelte'
  import EventEditor from './EventEditor.svelte'
  import EventPopover from './EventPopover.svelte'
  import MonthGrid from './MonthGrid.svelte'
  import { swipe } from './swipe'
  import TaskPopover from './TaskPopover.svelte'
  import TimeGrid from './TimeGrid.svelte'

  const hasTasks = $derived(sections().tasks)
  const days = $derived(visibleDays())
  const view = $derived(calendar.query.trim() ? 'agenda' : calendarView())
  const views: { id: CalendarView; label: MessageKey }[] = $derived([
    { id: 'day', label: 'calendar.day' },
    ...(app.narrow ? [{ id: 'threeDays', label: 'calendar.threeDays' } as const] : []),
    { id: 'week', label: 'calendar.week' },
    { id: 'month', label: 'calendar.month' },
    { id: 'agenda', label: 'calendar.agenda' },
  ])

  const searching = $derived(calendar.searching || calendar.query !== '')
  let searchBar = $state<HTMLElement>()
  $effect(() => searchBar?.querySelector('input')?.focus())
  backCloses(() => searching, closeSearch)

  function closeSearch() {
    calendar.query = ''
    calendar.searching = false
  }

  function togglePanel() {
    if (hasDrawer()) app.drawerOpen = true
    else app.prefs.panelOpen = !app.prefs.panelOpen
  }

  /** Changes only with the days, not with the minute of the clock. */
  const range = $derived(`${days[0]?.getTime()} ${days.at(-1)?.getTime()} ${calendar.query}`)
  $effect(() => {
    void [range, app.revision]
    void attempt(refreshCalendar)
  })
</script>

{#snippet viewList()}
  <select class="pill" aria-label={t('calendar.view')} bind:value={calendarView, (view) => (app.prefs.calendarView = view)}>
    {#each views as item (item.id)}<option value={item.id}>{t(item.label)}</option>{/each}
  </select>
{/snippet}

{#snippet period()}
  <button type="button" class="pill today" onclick={goToday}>{t('date.today')}</button>
  <span class="arrows">
    <IconButton icon="left" label={t('calendar.previous')} onclick={() => move(-1)} />
    <IconButton icon="right" label={t('calendar.next')} onclick={() => move(1)} />
  </span>
{/snippet}

<CalendarPanel />
<main class="section">
  {#if searching}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="topbar"
      bind:this={searchBar}
      onkeydown={(event) => event.key === 'Escape' && closeSearch()}
    >
      <IconButton icon="back" label={t('calendar.closeSearch')} onclick={closeSearch} />
      <SearchBar
        label={t('calendar.search')}
        value={calendar.query}
        oninput={(text) => (calendar.query = text)}
      />
    </div>
  {:else}
    <div class="topbar">
      <IconButton icon="menu" label={t('panel.toggle')} onclick={togglePanel} />
      {#if !app.narrow}{@render period()}{/if}
      <h1>{title()}</h1>
      <span class="space"></span>
      <IconButton
        icon="search"
        label={t('calendar.search')}
        onclick={() => (calendar.searching = true)}
      />
      {#if !app.narrow}
        {@render viewList()}
        {#if hasTasks && !tasksApart()}
          <button
            type="button"
            class={['pill', 'toggle', { on: app.prefs.tasksOpen }]}
            aria-pressed={app.prefs.tasksOpen}
            title={t('section.tasks')}
            aria-label={t('section.tasks')}
            onclick={() => (app.prefs.tasksOpen = !app.prefs.tasksOpen)}
          >
            <Icon name={app.prefs.tasksOpen ? 'tasksFill' : 'tasks'} size={20} />
          </button>
        {/if}
      {/if}
    </div>
  {/if}
  <div class="content">
    <section class="surface calendar" aria-label={t('section.calendar')}>
      {#if app.narrow && !searching}
        <header>
          {@render period()}
          <span class="space"></span>
          {@render viewList()}
        </header>
      {/if}
      <div class="view" {@attach swipe((direction) => calendar.query.trim() || move(direction))}>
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
    <button type="button" class="new-button floating" onclick={create}>
      <Icon name="add" />
      {t('calendar.create.any')}
    </button>
  {/if}
</main>

{#if calendar.popover}<EventPopover popover={calendar.popover} />{/if}
{#if calendar.task}<TaskPopover place={calendar.task} />{/if}
{#if calendar.menu}<Menu menu={calendar.menu} onclose={() => (calendar.menu = undefined)} />{/if}
{#if calendar.editing}<EventEditor event={calendar.editing} />{/if}

<style>
  .space {
    flex: 1;
  }

  .calendar {
    display: flex;
    flex: 1;
    flex-direction: column;
    overflow: hidden;
  }

  .tasks {
    flex: none;
    min-width: 0;
  }

  .topbar {
    padding-left: 8px;
  }

  header {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 52px;
    padding: 0 12px;
  }

  h1 {
    min-width: 0;
    overflow: hidden;
    font-weight: 400;
    font-size: 22px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  h1::first-letter {
    text-transform: uppercase;
  }

  .arrows {
    display: flex;
    flex: none;
  }

  .pill {
    flex: none;
    height: 40px;
    padding: 0 20px;
    border: 1px solid var(--outline);
    border-radius: 20px;
    background: none;
    font-weight: 500;
  }

  .pill:hover {
    background: var(--hover);
  }

  select.pill {
    padding: 0 12px 0 16px;
  }

  select option {
    background: var(--surface-raised);
  }

  .toggle {
    display: grid;
    place-items: center;
    width: 48px;
    padding: 0;
    color: var(--text-2);
  }

  .toggle.on {
    border-color: transparent;
    background: var(--selected);
    color: var(--selected-text);
  }

  .view {
    flex: 1;
    min-height: 0;
    /* Sideways is for turning pages, see swipe.ts. */
    touch-action: pan-y;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .topbar {
      gap: 4px;
    }

    .pill {
      height: 36px;
      padding: 0 14px;
    }
  }
</style>
