<script lang="ts">
  import { addMonths, monthDays, sameDay, startOfMonth } from '../lib/dates'
  import IconButton from '../lib/IconButton.svelte'
  import { formats, t } from '../lib/i18n'
  import { calendar, visibleDays, weekStart } from './calendar.svelte'

  /** Follows the open date, but can look at other months on its own. */
  let month = $derived(startOfMonth(calendar.date))
  const shown = $derived(monthDays(month, weekStart))
  const active = $derived(new Set(visibleDays().map((day) => day.toDateString())))
</script>

<div class="mini">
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
          today: sameDay(day, calendar.now),
        }}
        aria-label={formats.fullDay(day)}
        aria-current={sameDay(day, calendar.now) ? 'date' : undefined}
        aria-pressed={sameDay(day, calendar.date)}
        onclick={() => (calendar.date = day)}
      >
        {day.getDate()}
      </button>
    {/each}
  </div>
</div>

<style>
  .mini {
    max-width: 280px;
    margin-top: 20px;
    padding: 0 8px;
  }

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
