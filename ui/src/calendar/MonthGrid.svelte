<script lang="ts">
  import type { CalendarEvent } from '../lib/api'
  import { app, openMenu } from '../lib/app.svelte'
  import { sameDay, toIso } from '../lib/dates'
  import { formats, t } from '../lib/i18n'
  import { tasksOn } from '../tasks/tasks.svelte'
  import {
    calendar,
    canEdit,
    isOn,
    newEvent,
    openDay,
    openPopover,
    placeMenu,
    reschedule,
    shiftDays,
  } from './calendar.svelte'
  import EventChip from './EventChip.svelte'
  import TaskChip from './TaskChip.svelte'

  let { days }: { days: Date[] } = $props()

  /** Chips are 22 px high with a gap of 2 px; the day number and the padding take 34 px. */
  let height = $state(0)
  const room = $derived(Math.max(0, Math.floor((height / 6 - 34) / 24)))

  let grid = $state<HTMLDivElement>()
  let drag = $state<{ event: CalendarEvent; from: number; to: number }>()

  const cells = $derived(
    days.map((day) => {
      // Events of whole days first, so that a long one stays in one line.
      const events = calendar.events
        .filter((event) => isOn(event, day))
        .sort((a, b) => a.time.kind.localeCompare(b.time.kind))
      const tasks = app.prefs.tasksInCalendar ? tasksOn(toIso(day)) : []
      const total = events.length + tasks.length
      // The line "more" takes the place of one chip.
      const fits = total > room ? Math.max(0, room - 1) : total
      return {
        day,
        events: events.slice(0, fits),
        tasks: tasks.slice(0, Math.max(0, fits - events.length)),
        more: total - fits,
      }
    }),
  )

  function cellAt(pointer: PointerEvent): number {
    const box = grid?.getBoundingClientRect()
    if (!box) return 0
    const part = (value: number, count: number) =>
      Math.max(0, Math.min(count - 1, Math.floor(value * count)))
    return (
      part((pointer.clientY - box.top) / box.height, 6) * 7 +
      part((pointer.clientX - box.left) / box.width, 7)
    )
  }

  function begin(pointer: PointerEvent, event: CalendarEvent) {
    if (pointer.button !== 0 || pointer.ctrlKey || pointer.pointerType === 'touch' || !canEdit(event)) return
    const from = cellAt(pointer)
    drag = { event, from, to: from }
  }

  function onpointerup() {
    if (!drag) return
    const { event, from, to } = drag
    drag = undefined
    if (from === to) return
    const before = $state.snapshot(event)
    void reschedule(before, shiftDays(before, to - from))
  }

  const wholeDay = (day: Date) => {
    const iso = toIso(day)
    return { kind: 'allDay' as const, startDate: iso, endDate: iso }
  }

  function create(click: MouseEvent, day: Date) {
    if (app.narrow) {
      openDay(day)
      return
    }
    const event = newEvent(wholeDay(day))
    if (event) openPopover(event, click)
  }
</script>

<svelte:window
  onpointermove={(pointer) => drag && (drag.to = cellAt(pointer))}
  {onpointerup}
  onkeydown={(event) => event.key === 'Escape' && (drag = undefined)}
/>

<div class="month">
  <div class="weekdays" aria-hidden="true">
    {#each days.slice(0, 7) as day (day.getDay())}<span>{formats.weekday(day)}</span>{/each}
  </div>
  <div class="grid" bind:this={grid} bind:clientHeight={height}>
    {#each cells as { day, events, tasks, more }, index (day.getTime())}
      <!-- "New event" does the same for the keyboard. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class={['cell', { target: drag && drag.from !== drag.to && drag.to === index }]}
        onclick={(click) => create(click, day)}
        oncontextmenu={(click) => openMenu(click, placeMenu(wholeDay(day), day))}
      >
        <button
          type="button"
          class={{
            number: true,
            outside: day.getMonth() !== calendar.date.getMonth(),
            today: sameDay(day, calendar.now),
          }}
          aria-label={formats.fullDay(day)}
          onclick={(click) => {
            click.stopPropagation()
            openDay(day)
          }}>{day.getDate()}</button
        >
        {#each events as event (event.id)}
          <EventChip
            {event}
            {day}
            first={index % 7 === 0}
            onpointerdown={(pointer) => begin(pointer, event)}
          />
        {/each}
        {#each tasks as task (task.id)}<TaskChip {task} />{/each}
        {#if more > 0}
          <button
            type="button"
            class="more"
            onclick={(click) => {
              click.stopPropagation()
              openDay(day)
            }}>{t('calendar.more', { count: more })}</button
          >
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .month {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .weekdays,
  .grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
  }

  .weekdays {
    padding: 10px 0 6px;
    color: var(--text-2);
    font-weight: 550;
    font-size: 11px;
    text-align: center;
    text-transform: uppercase;
  }

  .grid {
    flex: 1;
    grid-template-rows: repeat(6, minmax(0, 1fr));
    min-height: 0;
  }

  .cell {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding: 4px 3px;
    overflow: hidden;
    border-top: 1px solid var(--outline-variant);
  }

  .cell:not(:nth-child(7n + 1)) {
    border-left: 1px solid var(--outline-variant);
  }

  .cell.target {
    background: var(--selected);
  }

  .number {
    align-self: center;
    flex: none;
    min-width: 26px;
    height: 26px;
    border-radius: 13px;
    font-weight: 500;
    font-size: 13px;
  }

  .number:hover {
    background: var(--hover);
  }

  .number.outside {
    color: var(--text-3);
  }

  .number.today {
    background: var(--primary);
    color: var(--on-primary);
  }

  .more {
    height: 20px;
    padding: 0 6px;
    border-radius: 7px;
    color: var(--text-2);
    font-weight: 600;
    font-size: 12px;
    text-align: start;
    white-space: nowrap;
  }

  .more:hover {
    background: var(--hover);
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .cell {
      padding: 4px 1px;
    }

    .cell :global(.chip .dot),
    .cell :global(.chip .time) {
      display: none;
    }

    .cell :global(.chip) {
      padding: 0 3px;
      font-size: 11px;
    }

    .more {
      padding: 0 3px;
      font-size: 11px;
    }
  }
</style>
