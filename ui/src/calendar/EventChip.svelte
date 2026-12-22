<script lang="ts">
  import type { CalendarEvent } from '../lib/api'
  import { fromIso, fromSeconds, sameDay } from '../lib/dates'
  import { openMenu } from '../lib/app.svelte'
  import { formats } from '../lib/i18n'
  import { colorsOf, eventMenu, isPast, openFrom, timeText } from './calendar.svelte'

  interface Props {
    event: CalendarEvent
    /** The day that the chip is on, to join the parts of a longer event. */
    day: Date
    /** The first day in the row, which repeats the title. */
    first: boolean
    onpointerdown?: (pointer: PointerEvent) => void
  }

  let { event, day, first, onpointerdown }: Props = $props()

  const range = $derived(
    event.time.kind === 'allDay'
      ? { start: fromIso(event.time.startDate), end: fromIso(event.time.endDate) }
      : undefined,
  )
  const before = $derived(range !== undefined && !sameDay(range.start, day))
  const after = $derived(range !== undefined && !sameDay(range.end, day))
</script>

<button
  type="button"
  class={['chip', { solid: range, before, after, past: isPast(event) }]}
  style={colorsOf(event)}
  title={`${event.title}, ${timeText(event)}`}
  aria-label={`${event.title}, ${timeText(event, true)}`}
  {onpointerdown}
  oncontextmenu={(click) => openMenu(click, eventMenu(event, click))}
  onclick={(click) => {
    click.stopPropagation()
    openFrom(event, click)
  }}
>
  {#if event.time.kind === 'timed'}
    <span class="dot"></span>
    <span class="time">{formats.time(fromSeconds(event.time.startsAt))}</span>
  {/if}
  <span class="title">{!before || first ? event.title : ' '}</span>
</button>

<style>
  .chip {
    display: flex;
    align-items: center;
    gap: 5px;
    width: 100%;
    height: 22px;
    padding: 0 6px;
    overflow: hidden;
    border-radius: 6px;
    font-size: 12px;
    text-align: start;
    white-space: nowrap;
    touch-action: pan-y;
  }

  .chip:hover {
    background: var(--hover);
  }

  .chip.solid {
    background: var(--color);
    color: var(--on-color);
    font-weight: 500;
  }

  .chip.solid:hover {
    background: color-mix(in srgb, var(--color) 88%, var(--text));
  }

  .chip.solid.past {
    background: color-mix(in srgb, var(--color) 35%, var(--surface-1));
    color: var(--text);
  }

  .chip.past:not(.solid) {
    opacity: 0.65;
  }

  .time {
    flex: none;
    color: var(--text-2);
  }

  .before {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }

  .after {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }

  .dot {
    width: 8px;
    height: 8px;
    background: var(--color);
  }

  .title {
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
