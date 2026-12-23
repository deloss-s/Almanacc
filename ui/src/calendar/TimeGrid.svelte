<script lang="ts" module>
  /** Where the hours were scrolled to last. A new page begins there. */
  const scroll: { top?: number } = {}
</script>

<script lang="ts">
  import { onMount } from 'svelte'
  import type { CalendarEvent, EventTime, Task } from '../lib/api'
  import { app, openMenu } from '../lib/app.svelte'
  import {
    addDays,
    atMinutes,
    days as daysFrom,
    fromClock,
    fromSeconds,
    MINUTES_PER_DAY,
    minutesOfDay,
    sameDay,
    startOfDay,
    toIso,
    toSeconds,
  } from '../lib/dates'
  import { formats, t } from '../lib/i18n'
  import { placeOverlaps, type Span } from '../lib/layout'
  import { tasksOn } from '../tasks/tasks.svelte'
  import {
    calendar,
    colorsOf,
    canEdit,
    eventMenu,
    eventsOn,
    isOn,
    isPast,
    minutesOn,
    newEvent,
    openDay,
    openFrom,
    openPopover,
    placeMenu,
    reschedule,
    timeText,
  } from './calendar.svelte'
  import EventChip from './EventChip.svelte'
  import TaskChip from './TaskChip.svelte'

  let { days }: { days: Date[] } = $props()

  /** Two fingers change it, see gestures.ts. The styles follow `--hour` at once, this one afterwards. */
  const hour = $derived(app.prefs.hourHeight)
  const SNAP = 15
  /** Short events still get the height of one line, in minutes. */
  const shortest = $derived((19 / hour) * 60)
  /** A place on the scale of the hours. */
  const down = (minutes: number) => `calc(var(--hour) * ${minutes / 60})`

  interface Drag {
    kind: 'create' | 'move' | 'start' | 'end'
    event: CalendarEvent
    from: { day: number; minutes: number }
    time: EventTime & { kind: 'timed' }
    moved: boolean
  }

  /** What stands at its time. */
  type Item = Span & ({ event: CalendarEvent; task?: undefined } | { task: Task; event?: undefined })

  let scroller = $state<HTMLDivElement>()
  let grid = $state<HTMLDivElement>()
  let drag = $state<Drag>()
  /** A click follows the end of a drag and must not open the event. */
  let swallowClick = false

  const hours = daysFrom(startOfDay(new Date()), 1).flatMap((day) =>
    Array.from({ length: 23 }, (_, index) => formats.hour(atMinutes(day, (index + 1) * 60))),
  )
  const timedOn = (day: Date) => {
    const events = eventsOn(day).filter((event) => event.time.kind === 'timed')
    if (!drag?.moved) return events
    const { id } = drag.event
    const preview = { ...drag.event, time: drag.time }
    const others = events.filter((event) => event.id !== id)
    return isOn(preview, day) ? [...others, preview] : others
  }
  const tasksAt = (day: Date, hasTime: boolean) =>
    app.prefs.tasksInCalendar
      ? tasksOn(toIso(day)).filter((task) => (task.dueTime !== null) === hasTime)
      : []
  const columns = $derived(
    days.map((day) =>
      placeOverlaps<Item>([
        ...tasksAt(day, true).map((task) => {
          const start = minutesOfDay(fromClock(day, task.dueTime ?? ''))
          return { task, start, end: start + shortest }
        }),
        ...timedOn(day).map((event) => {
            const { start, end } = minutesOn(event.time as Drag['time'], day)
            return { event, start, end: Math.max(end, start + shortest) }
        }),
      ]),
    ),
  )
  /** Like GMT+3. */
  const zone =
    new Intl.DateTimeFormat('en', { timeZoneName: 'shortOffset' })
      .formatToParts(new Date())
      .find((part) => part.type === 'timeZoneName')?.value ?? ''
  const nowMinutes = $derived(minutesOfDay(calendar.now))

  onMount(() => scroller?.scrollTo({ top: scroll.top ?? hour * 7.5 }))

  function onscroll() {
    // Pages at the sides only follow.
    if (scroller && !scroller.closest('[inert]')) scroll.top = scroller.scrollTop
  }

  function locate(pointer: PointerEvent | MouseEvent) {
    const box = grid?.getBoundingClientRect()
    if (!box) return { day: 0, minutes: 0 }
    const day = Math.floor(((pointer.clientX - box.left) / box.width) * days.length)
    const minutes = ((pointer.clientY - box.top) / hour) * 60
    return {
      day: Math.max(0, Math.min(days.length - 1, day)),
      minutes: Math.max(0, Math.min(MINUTES_PER_DAY, minutes)),
    }
  }

  const snap = (minutes: number) => Math.round(minutes / SNAP) * SNAP
  const at = (day: number, minutes: number) =>
    toSeconds(atMinutes(days[day] ?? calendar.date, minutes))

  /** A finger scrolls the page, so only a mouse or a pen drags. */
  function begin(pointer: PointerEvent, kind: Drag['kind'], event?: CalendarEvent) {
    // With Control, a Mac makes a right click of it.
    if (pointer.button !== 0 || pointer.ctrlKey || pointer.pointerType === 'touch') return
    pointer.stopPropagation()
    const from = locate(pointer)
    if (event) {
      if (event.time.kind !== 'timed' || !canEdit(event)) return
      drag = { kind, event, from, time: { ...event.time }, moved: false }
      return
    }
    const minutes = Math.floor(from.minutes / 30) * 30
    const time = {
      kind: 'timed' as const,
      startsAt: at(from.day, minutes),
      endsAt: at(from.day, minutes + 60),
    }
    const created = newEvent(time)
    if (created) drag = { kind, event: created, from: { ...from, minutes }, time, moved: false }
  }

  function onpointermove(pointer: PointerEvent) {
    if (!drag || drag.event.time.kind !== 'timed') return
    const to = locate(pointer)
    const delta = snap(to.minutes - drag.from.minutes)
    if (!drag.moved && delta === 0 && to.day === drag.from.day) return
    drag.moved = true
    const before = drag.event.time
    if (drag.kind === 'move') {
      const start = fromSeconds(before.startsAt)
      const day = addDays(startOfDay(start), to.day - drag.from.day)
      const startsAt = toSeconds(atMinutes(day, minutesOfDay(start) + delta))
      drag.time = { ...before, startsAt, endsAt: startsAt + before.endsAt - before.startsAt }
    } else if (drag.kind === 'create') {
      const a = drag.from.minutes
      const b = snap(to.minutes)
      drag.time = {
        kind: 'timed',
        startsAt: at(drag.from.day, Math.min(a, b)),
        endsAt: at(drag.from.day, Math.max(a, b, Math.min(a, b) + SNAP)),
      }
    } else {
      const shortest = SNAP * 60
      const edge = at(to.day, snap(to.minutes))
      drag.time =
        drag.kind === 'start'
          ? { ...before, startsAt: Math.min(edge, before.endsAt - shortest) }
          : { ...before, endsAt: Math.max(edge, before.startsAt + shortest) }
    }
  }

  function onpointerup(pointer: PointerEvent) {
    if (!drag) return
    const { kind, event, time, moved } = drag
    drag = undefined
    if (kind === 'create') {
      openPopover({ ...event, time }, pointer)
      return
    }
    if (!moved) return
    swallowClick = true
    setTimeout(() => (swallowClick = false))
    const before = $state.snapshot(event)
    void reschedule(before, { ...before, time: { ...time } })
  }

  /** The hour from the half that was clicked. */
  function hourAt(click: MouseEvent): { day: number; time: EventTime } {
    const { day, minutes } = locate(click)
    const start = Math.floor(minutes / 30) * 30
    return { day, time: { kind: 'timed', startsAt: at(day, start), endsAt: at(day, start + 60) } }
  }

  /** A tap on an empty place. The mouse is handled by the drag above. */
  function tap(click: MouseEvent) {
    if ((click as PointerEvent).pointerType !== 'touch') return
    const event = newEvent(hourAt(click).time)
    if (event) openPopover(event, click)
  }

  function onplacemenu(click: MouseEvent) {
    const { day, time } = hourAt(click)
    openMenu(click, placeMenu(time, days[day] ?? calendar.date))
  }

  const showsQuickCreate = $derived(calendar.popover?.event.id === null)
</script>

<svelte:window
  {onpointermove}
  {onpointerup}
  onkeydown={(event) => event.key === 'Escape' && (drag = undefined)}
/>

<div class={['time-grid', { dense: app.narrow && days.length > 3 }]} bind:this={scroller} style:--days={days.length} style:--hour={`${hour}px`} {onscroll}>
  <div class="head">
    <div class="corner">{zone}</div>
    {#each days as day, index (day.getTime())}
      <div class="day" data-day={toIso(day)}>
        <button
          type="button"
          class={{ today: sameDay(day, calendar.now) }}
          aria-label={formats.fullDay(day)}
          onclick={() => openDay(day)}
        >
          {formats.weekday(day)} <span>{day.getDate()}</span>
        </button>
        <div class="all-day">
          {#each eventsOn(day).filter((event) => event.time.kind === 'allDay') as event (event.id)}
            <EventChip {event} {day} first={index === 0} />
          {/each}
          {#each tasksAt(day, false) as task (task.id)}<TaskChip {task} />{/each}
        </div>
      </div>
    {/each}
  </div>
  <div class="body">
    <div class="hours" aria-hidden="true">
      {#each hours as hour, index (index)}
        <span style:top={down((index + 1) * 60)}>{hour}</span>
      {/each}
    </div>
    <!-- "New event" does the same for the keyboard. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="grid"
      bind:this={grid}
      onpointerdown={(pointer) => begin(pointer, 'create')}
      onclick={tap}
      oncontextmenu={onplacemenu}
    >
      {#each days as day, index (day.getTime())}
        <div class={['column', { today: sameDay(day, calendar.now) }]} data-day={toIso(day)}><div class="events">
          {#each columns[index] ?? [] as { item, column, columns: shared } (item.task ? `task ${item.task.id}` : item.event.id)}
            {#if item.task}
              <!-- The chip has buttons of its own. -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="task"
                style:top={down(item.start)}
                style:left={`${(column / shared) * 100}%`}
                style:width={`${100 / shared}%`}
                onpointerdown={(pointer) => pointer.stopPropagation()}
              >
                <TaskChip task={item.task} placed />
              </div>
            {:else}
            {const { event } = $derived(item)}
            {const minutes = $derived(item.end - item.start)}
            {const height = $derived((minutes / 60) * hour)}
            <button
              type="button"
              class={['event', { low: height < 60, short: height < 40, past: isPast(event), dragged: drag?.event.id === event.id }]}
              style={colorsOf(event)}
              style:top={down(item.start)}
              style:height={`calc(${down(minutes)} - 2px)`}
              style:left={`${(column / shared) * 100}%`}
              style:width={`${100 / shared}%`}
              aria-label={`${event.title}, ${timeText(event, true)}`}
              onpointerdown={(pointer) => begin(pointer, 'move', event)}
              onclick={(click) => {
                click.stopPropagation()
                if (!swallowClick) openFrom(event, click)
              }}
              oncontextmenu={(click) => openMenu(click, eventMenu(event, click))}
            >
              <strong>{event.title || t('calendar.noTitle')}</strong>
              <span>{timeText(event)}</span>
              {#if event.location && height >= 72}<span>{event.location}</span>{/if}
              {#if canEdit(event) && event.id !== null}
                <i class="edge top" onpointerdown={(pointer) => begin(pointer, 'start', event)}></i>
                <i class="edge" onpointerdown={(pointer) => begin(pointer, 'end', event)}></i>
              {/if}
            </button>
            {/if}
          {/each}
          </div>
          {#if showsQuickCreate && calendar.popover?.event.time.kind === 'timed' && isOn(calendar.popover.event, day)}
            {const span = $derived(minutesOn(calendar.popover.event.time, day))}
            <div
              class="draft"
              style:top={down(span.start)}
              style:height={`calc(${down(span.end - span.start)} - 2px)`}
            ></div>
          {/if}
          {#if sameDay(day, calendar.now)}
            <div class="now" style:top={down(nowMinutes)}></div>
          {/if}
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .time-grid {
    height: 100%;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .head,
  .body {
    display: grid;
    grid-template-columns: 60px minmax(0, 1fr);
  }

  .head {
    position: sticky;
    top: 0;
    z-index: 4;
    grid-template-columns: 60px repeat(var(--days), minmax(0, 1fr));
    padding-right: 12px;
    border-bottom: 1px solid var(--outline-variant);
    background: var(--surface-1);
  }

  .body {
    padding-right: 12px;
  }

  .day {
    min-width: 0;
    padding-bottom: 4px;
  }

  .day > button {
    display: grid;
    justify-items: center;
    width: 100%;
    padding: 6px 0 4px;
    color: var(--text-2);
    font-weight: 550;
    font-size: 11px;
    text-transform: uppercase;
  }

  .day > button span {
    display: grid;
    place-items: center;
    min-width: 44px;
    height: 44px;
    border-radius: 22px;
    color: var(--text);
    font-weight: 400;
    font-size: 25px;
  }

  .day > button:hover span {
    background: var(--hover);
  }

  .day > .today {
    color: var(--primary);
    font-weight: 650;
  }

  .day > .today span {
    background: var(--primary);
    color: var(--on-primary);
  }

  .corner {
    align-self: end;
    padding: 0 8px 6px 0;
    color: var(--text-3);
    font-size: 10px;
    text-align: end;
  }

  .all-day {
    display: grid;
    gap: 2px;
    padding-right: 6px;
    max-height: 104px;
    overflow-y: auto;
  }

  .hours {
    position: relative;
    height: calc(var(--hour) * 24);
    color: var(--text-3);
    font-size: 11px;
  }

  .hours span {
    position: absolute;
    right: 10px;
    transform: translateY(-50%);
    white-space: nowrap;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(var(--days), minmax(0, 1fr));
    height: calc(var(--hour) * 24);
    background: repeating-linear-gradient(
      transparent 0 calc(var(--hour) - 1px),
      var(--outline-variant) calc(var(--hour) - 1px) var(--hour)
    );
  }

  .column {
    position: relative;
    border-left: 1px solid var(--outline-variant);
  }

  /* A free strip at the side, where a click makes a new event. */
  .events {
    position: absolute;
    inset: 0 10px 0 0;
    pointer-events: none;
  }

  .events > .task {
    position: absolute;
    padding-right: 1px;
    pointer-events: auto;
  }

  .events > .event {
    pointer-events: auto;
  }

  .event {
    position: absolute;
    display: flex;
    flex-direction: column;
    padding: 4px 8px;
    overflow: hidden;
    border: 1px solid var(--surface-1);
    border-radius: 7px;
    background: var(--color);
    color: var(--on-color);
    font-size: 12px;
    line-height: 1.35;
    text-align: start;
  }

  .event:hover {
    z-index: 1;
    background: color-mix(in srgb, var(--color) 88%, var(--text));
  }

  .event.past {
    background: color-mix(in srgb, var(--color) 35%, var(--surface-1));
    color: var(--text);
  }

  .event strong {
    flex: none;
    max-height: 2.7em;
    overflow: hidden;
    font-weight: 600;
  }

  .event span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* One line for the title leaves room for the time. */
  .event.low strong {
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .event.short {
    flex-direction: row;
    gap: 4px;
    padding: 1px 8px;
    white-space: nowrap;
  }

  .event.short strong::after {
    content: ',';
  }

  .event.dragged {
    z-index: 3;
    box-shadow: var(--shadow-3);
  }

  /* A week on a phone: narrow columns, so the titles take every line, and the card has the time. */
  .dense .head,
  .dense .body {
    padding-right: 4px;
  }

  .dense .head {
    grid-template-columns: 42px repeat(var(--days), minmax(0, 1fr));
  }

  .dense .body {
    grid-template-columns: 42px minmax(0, 1fr);
  }

  .dense .hours {
    font-size: 10px;
  }

  .dense .hours span {
    right: 5px;
  }

  .dense .corner {
    padding-right: 4px;
    font-size: 9px;
  }

  .dense .all-day {
    padding-right: 2px;
  }

  .dense .all-day :global(.chip) {
    font-size: 11px;
  }

  .dense .all-day :global(.check) {
    width: 18px;
  }

  .dense .event {
    padding: 2px 3px;
    font-size: 11px;
    line-height: 1.2;
  }

  .dense .event strong {
    flex: 0 1 auto;
    max-height: none;
    font-weight: 550;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .dense .event.short strong {
    white-space: nowrap;
  }

  .dense .event.short strong::after {
    content: none;
  }

  .dense .event span {
    display: none;
  }

  .edge {
    position: absolute;
    inset: auto 0 0;
    height: 6px;
    cursor: ns-resize;
  }

  .edge.top {
    inset: 0 0 auto;
  }

  .draft {
    position: absolute;
    inset: 0 3px auto 0;
    border: 2px solid var(--primary);
    border-radius: 7px;
    background: color-mix(in srgb, var(--primary) 16%, transparent);
    pointer-events: none;
  }

  .now {
    position: absolute;
    inset: 0 0 auto;
    z-index: 2;
    height: 2px;
    background: var(--danger);
    pointer-events: none;
  }

  .now::before {
    content: '';
    position: absolute;
    top: -4px;
    left: -5px;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: inherit;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .head {
      grid-template-columns: 52px repeat(var(--days), minmax(0, 1fr));
      padding-right: 4px;
    }

    .body {
      grid-template-columns: 52px minmax(0, 1fr);
      padding: 0 4px 88px 0;
    }

    .hours span {
      right: 6px;
    }

    .events {
      right: 3px;
    }

    .dense .events {
      right: 1px;
    }

    .day > button span {
      min-width: 36px;
      height: 36px;
      font-size: 20px;
    }
  }
</style>
