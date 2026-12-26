<!-- How an event repeats: a list of common rules, and a form for others. -->
<script lang="ts">
  import DatePicker from '../lib/DatePicker.svelte'
  import { addDays } from '../lib/dates'
  import Dialog from '../lib/Dialog.svelte'
  import { formats, t } from '../lib/i18n'
  import { weekStart } from './calendar.svelte'
  import {
    monthlyText,
    ownRepeat,
    presets,
    ruleText,
    suggestedEnd,
    writeRule,
    type Repeat,
    type Unit,
  } from './repeat'

  interface Props {
    /** The value of an `RRULE`, or nothing. */
    rule: string
    /** The first day of the event. */
    day: Date
    /** The event has dates that no rule names. */
    irregular: boolean
    onchange: (rule: string) => void
  }

  let { rule, day, irregular, onchange }: Props = $props()

  const OWN = 'own'
  const IRREGULAR = 'irregular'
  let own = $state<Repeat>()
  let end = $state<'never' | 'until' | 'count'>('never')

  const offered = $derived(presets(day))
  const isOther = $derived(rule !== '' && !offered.includes(rule))
  const value = $derived(rule || (irregular ? IRREGULAR : ''))
  // 4 January 2026 was a Sunday.
  const week = Array.from({ length: 7 }, (_, index) => addDays(new Date(2026, 0, 4 + weekStart), index))
  const isLast = $derived(addDays(day, 7).getMonth() !== day.getMonth())
  const units: Unit[] = ['DAILY', 'WEEKLY', 'MONTHLY', 'YEARLY']
  const unitKeys = {
    DAILY: 'repeat.days',
    WEEKLY: 'repeat.weeks',
    MONTHLY: 'repeat.months',
    YEARLY: 'repeat.years',
  } as const

  function choose(select: HTMLSelectElement) {
    const chosen = select.value
    // The list shows the rule itself, not the way to the form.
    select.value = value
    if (chosen !== OWN) return onchange(chosen === IRREGULAR ? '' : chosen)
    own = ownRepeat(rule, day)
    end = own.until ? 'until' : own.count ? 'count' : 'never'
    own.until ??= suggestedEnd(own.unit, day)
    own.count ??= 10
  }

  const isWhole = (number: number | null) =>
    number !== null && Number.isInteger(number) && number >= 1 && number <= 999
  const isComplete = $derived(
    own !== undefined && isWhole(own.interval) && (end !== 'count' || isWhole(own.count)),
  )

  function toggle(weekday: number) {
    if (!own) return
    const others = own.weekdays.filter((one) => one !== weekday)
    if (others.length === own.weekdays.length) others.push(weekday)
    if (others.length > 0) own.weekdays = others.sort((a, b) => a - b)
  }

  function finish() {
    if (!own || !isComplete) return
    const until = end === 'until' ? own.until : null
    const count = end === 'count' ? own.count : null
    onchange(writeRule({ ...own, until, count }, day))
    own = undefined
  }
</script>

<label class="field">
  {t('repeat.title')}
  <select {value} onchange={(event) => choose(event.currentTarget)}>
    <option value="">{t('repeat.never')}</option>
    {#if irregular && !rule}<option value={IRREGULAR}>{t('repeat.irregular')}</option>{/if}
    {#each offered as one (one)}
      <option value={one}>{ruleText(one, day)}</option>
    {/each}
    {#if isOther}<option value={rule}>{ruleText(rule, day)}</option>{/if}
    <option value={OWN}>{t('repeat.own')}</option>
  </select>
</label>

{#if own}
  <Dialog label={t('repeat.ownTitle')} width={400} onclose={() => (own = undefined)}>
    <div class="own">
      <h2>{t('repeat.ownTitle')}</h2>
      <div class="line">
        <span>{t('repeat.every')}</span>
        <input type="number" min="1" max="999" aria-label={t('repeat.every')} bind:value={own.interval} />
        <select aria-label={t('reminder.unit')} bind:value={own.unit}>
          {#each units as unit (unit)}<option value={unit}>{t(unitKeys[unit])}</option>{/each}
        </select>
      </div>
      {#if own.unit === 'WEEKLY'}
        <div class="week" role="group" aria-label={t('repeat.onDays')}>
          {#each week as weekday (weekday.getDay())}
            <button
              type="button"
              aria-pressed={own.weekdays.includes(weekday.getDay())}
              aria-label={formats.weekdayLong(weekday)}
              title={formats.weekdayLong(weekday)}
              onclick={() => toggle(weekday.getDay())}>{formats.weekdayNarrow(weekday)}</button
            >
          {/each}
        </div>
      {:else if own.unit === 'MONTHLY'}
        <select class="wide" aria-label={t('repeat.onDays')} bind:value={own.monthly}>
          <option value="date">{t('repeat.monthly')} {monthlyText('date', day)}</option>
          {#if day.getDate() <= 28}
            <option value="weekday">{t('repeat.monthly')} {monthlyText('weekday', day)}</option>
          {/if}
          {#if isLast}
            <option value="lastWeekday">{t('repeat.monthly')} {monthlyText('lastWeekday', day)}</option>
          {/if}
        </select>
      {/if}
      <fieldset>
        <legend>{t('repeat.ends')}</legend>
        <label class="line"><input type="radio" value="never" bind:group={end} />{t('repeat.endsNever')}</label>
        <div class="line">
          <label class="line"><input type="radio" value="until" bind:group={end} />{t('repeat.endsOn')}</label>
          <DatePicker
            label={t('repeat.endsOn')}
            value={own.until}
            onchange={(last) => {
              if (own) own.until = last
              end = 'until'
            }}
          />
        </div>
        <div class="line">
          <label class="line"><input type="radio" value="count" bind:group={end} />{t('repeat.endsAfter')}</label>
          <input
            type="number"
            min="1"
            max="999"
            aria-label={t('repeat.endsAfter')}
            bind:value={own.count}
            onfocus={() => (end = 'count')}
          />
          <span>{t('repeat.dates')}</span>
        </div>
      </fieldset>
      <footer>
        <button type="button" class="button text" onclick={() => (own = undefined)}>{t('action.cancel')}</button>
        <button type="button" class="button filled" disabled={!isComplete} onclick={finish}>{t('action.done')}</button>
      </footer>
    </div>
  </Dialog>
{/if}

<style>
  .own {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 18px;
  }

  h2 {
    font-size: 18px;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
  }

  .line .line {
    min-width: 96px;
  }

  .line :global(.picker) {
    width: auto;
  }

  .own select,
  [type='number'] {
    height: 40px;
    padding: 0 12px;
    border: 1px solid var(--outline);
    border-radius: 12px;
    background: transparent;
  }

  [type='number'] {
    width: 76px;
  }

  [type='radio'] {
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--primary);
  }

  .week {
    display: flex;
    justify-content: space-between;
    gap: 4px;
  }

  .week button {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: var(--hover);
    color: var(--text-2);
    font-weight: 550;
  }

  .week [aria-pressed='true'] {
    background: var(--primary);
    color: var(--on-primary);
  }

  fieldset {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0;
    color: var(--text-2);
    font-size: 12px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
