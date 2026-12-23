<script lang="ts">
  import { addMonths, firstDayOfWeek, monthDays, sameDay, startOfMonth } from './dates'
  import IconButton from './IconButton.svelte'
  import { formats, t } from './i18n'

  interface Props {
    selected: Date
    onpick: (day: Date) => void
    now?: Date
    /** Days that are marked together, like the week on the screen. */
    marked?: Date[]
  }

  let { selected, onpick, now = new Date(), marked = [] }: Props = $props()
  const weekStart = firstDayOfWeek()

  /** Follows the selected day, but can look at other months on its own. */
  let month = $derived(startOfMonth(selected))
  const shown = $derived(monthDays(month, weekStart))
  const active = $derived(new Set(marked.map((day) => day.toDateString())))
</script>

<div>
  <header>
    <strong>{formats.month(month)}</strong>
    <IconButton
      icon="left"
      label={t('calendar.previousMonth')}
      onclick={() => (month = addMonths(month, -1))}
    />
    <IconButton
      icon="right"
      label={t('calendar.nextMonth')}
      onclick={() => (month = addMonths(month, 1))}
    />
  </header>
  <div class="grid">
    {#each shown.slice(0, 7) as day (day.getDay())}
      <span class="weekday" aria-hidden="true">{formats.weekdayNarrow(day)}</span>
    {/each}
    {#each shown as day (day.getTime())}
      <button
        type="button"
        class={{
          outside: day.getMonth() !== month.getMonth(),
          active: active.size < 28 && active.has(day.toDateString()),
          today: sameDay(day, now),
        }}
        aria-label={formats.fullDay(day)}
        aria-current={sameDay(day, now) ? 'date' : undefined}
        aria-pressed={sameDay(day, selected)}
        onclick={() => onpick(day)}
      >
        {day.getDate()}
      </button>
    {/each}
  </div>
</div>

<style>
  header {
    display: flex;
    align-items: center;
    padding-left: 8px;
  }

  header :global(.icon-button) {
    width: 32px;
    height: 32px;
  }

  strong {
    flex: 1;
    font-weight: 600;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    margin-top: 4px;
  }

  .weekday {
    color: var(--text-3);
    font-size: 11px;
    line-height: 24px;
    text-align: center;
  }

  button:not(:global(.icon-button)) {
    aspect-ratio: 1;
    border-radius: 50%;
    font-size: 12px;
  }

  button:hover {
    background: var(--hover);
  }

  .outside {
    color: var(--text-3);
  }

  .active {
    background: var(--surface-4);
  }

  .grid [aria-pressed='true'] {
    background: var(--selected);
    color: var(--selected-text);
    font-weight: 650;
  }

  .grid .today {
    background: var(--primary);
    color: var(--on-primary);
    font-weight: 650;
  }
</style>
