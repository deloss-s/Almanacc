<!-- The reminders of an event as chips, with a button that adds one more. -->
<script lang="ts">
  import { app } from '../lib/app.svelte'
  import Dropdown from '../lib/Dropdown.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import { dayBefore, LONGEST, MOST, presets, reminderText, tidy } from './reminders'

  interface Props {
    /** Minutes before the start. */
    reminders: number[]
    /** Whether the event takes whole days. */
    isDay: boolean
    onchange: (reminders: number[]) => void
  }

  let { reminders, isDay, onchange }: Props = $props()
  let button = $state<HTMLButtonElement>()
  let isOpen = $state(false)

  let count = $state<number | null>(1)
  let unit = $state(60)
  let clock = $state('18:00')

  const text = (minutes: number) => reminderText(minutes, isDay, app.remindAt)
  const known = $derived(reminders.map(text))
  const others = $derived(presets(isDay, app.remindAt).filter((one) => !known.includes(text(one))))

  const own = $derived.by(() => {
    if (!count || !Number.isInteger(count)) return undefined
    const minutes = isDay ? dayBefore(count, clock) : count * unit
    // Less than an hour before midnight would mean the morning of the day.
    return minutes > (isDay ? 60 : 0) && minutes <= LONGEST ? minutes : undefined
  })

  function add(minutes: number | undefined) {
    if (minutes === undefined) return
    isOpen = false
    onchange(tidy([...reminders, minutes]))
  }
</script>

<div class="reminders" role="group" aria-label={t('reminder.title')}>
  {#each reminders as minutes (minutes)}
    <span class="one">
      {text(minutes)}
      <button
        type="button"
        aria-label={t('reminder.remove', { reminder: text(minutes) })}
        title={t('action.delete')}
        onclick={() => onchange(reminders.filter((other) => other !== minutes))}
      >
        <Icon name="close" size={16} />
      </button>
    </span>
  {/each}
  {#if reminders.length < MOST}
    <button
      type="button"
      class="add"
      aria-haspopup="dialog"
      bind:this={button}
      onclick={() => (isOpen = true)}
    >
      <Icon name="add" size={18} />{t('reminder.add')}
    </button>
  {/if}
</div>

{#if isOpen && button}
  <Dropdown anchor={button} label={t('reminder.add')} onclose={() => (isOpen = false)}>
    <div class="presets">
      {#each others as minutes (minutes)}
        <button type="button" onclick={() => add(minutes)}>{text(minutes)}</button>
      {/each}
    </div>
    <div class="own">
      <input
        type="number"
        min="1"
        max={isDay ? 28 : LONGEST / unit}
        aria-label={t('reminder.count')}
        bind:value={count}
        onkeydown={(event) => {
          if (event.key !== 'Enter') return
          event.preventDefault()
          add(own)
        }}
      />
      {#if isDay}
        <span>{t('reminder.daysAt')}</span>
        <input type="time" required aria-label={t('tasks.time')} bind:value={clock} />
      {:else}
        <select aria-label={t('reminder.unit')} bind:value={unit}>
          <option value={1}>{t('reminder.unitMinutes')}</option>
          <option value={60}>{t('reminder.unitHours')}</option>
          <option value={1440}>{t('reminder.unitDays')}</option>
          <option value={10080}>{t('reminder.unitWeeks')}</option>
        </select>
      {/if}
      <button
        type="button"
        class="button text"
        disabled={own === undefined}
        onclick={() => add(own)}>{t('action.add')}</button
      >
    </div>
  </Dropdown>
{/if}

<style>
  .reminders {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .one,
  .add {
    display: inline-flex;
    align-items: center;
    height: 34px;
    border-radius: 10px;
    font-size: 13px;
    white-space: nowrap;
  }

  .one {
    padding-left: 12px;
    background: color-mix(in srgb, var(--primary) 14%, transparent);
  }

  .one button {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 10px;
    color: var(--text-2);
  }

  .add {
    gap: 4px;
    padding: 0 12px 0 8px;
    color: var(--primary);
    font-weight: 550;
  }

  .one button:hover,
  .add:hover,
  .presets button:hover {
    background: var(--hover);
  }

  .presets {
    display: grid;
    min-width: 230px;
  }

  .presets button {
    min-height: 38px;
    padding: 0 12px;
    border-radius: 10px;
    text-align: start;
  }

  .own {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--outline-variant);
  }

  .own input,
  .own select {
    height: 38px;
    padding: 0 10px;
    border: 1px solid var(--outline);
    border-radius: 10px;
    background: none;
  }

  [type='number'] {
    width: 64px;
  }

  @media (pointer: coarse) {
    .one,
    .add,
    .one button {
      height: 40px;
    }

    .presets button {
      min-height: 44px;
    }
  }
</style>
