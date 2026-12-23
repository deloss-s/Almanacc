<!-- A button with a time of day. It opens a list, where the time can also be typed. -->
<script lang="ts">
  import { tick } from 'svelte'
  import { atMinutes, parseClock, toClock } from './dates'
  import Dropdown from './Dropdown.svelte'
  import { clockText, t } from './i18n'

  interface Props {
    /** `HH:MM`. */
    value: string | null
    label: string
    onchange: (value: string) => void
    placeholder?: string
    chip?: boolean
  }

  let { value, label, onchange, placeholder, chip }: Props = $props()
  let button = $state<HTMLButtonElement>()
  let isOpen = $state(false)
  let text = $state('')
  const typed = $derived(parseClock(text))

  const STEP = 30
  const midnight = new Date(2026, 0, 1)
  const times = Array.from({ length: (24 * 60) / STEP }, (_, index) =>
    toClock(atMinutes(midnight, index * STEP)),
  )
  /** The one that the list begins with. */
  const near = $derived.by(() => {
    const wanted = value ?? toClock(new Date())
    return times.findLast((time) => time <= wanted)
  })

  function pick(time: string) {
    isOpen = false
    if (time !== value) onchange(time)
  }
</script>

<button
  type="button"
  class={['picker', { chip }]}
  aria-label={value ? `${label}: ${clockText(value)}` : label}
  aria-haspopup="dialog"
  bind:this={button}
  onclick={() => {
    text = value ? clockText(value) : ''
    isOpen = true
  }}
>
  {value ? clockText(value) : (placeholder ?? label)}
</button>

{#if isOpen && button}
  <Dropdown anchor={button} {label} onclose={() => (isOpen = false)}>
    <input
      type="text"
      autocomplete="off"
      maxlength="12"
      placeholder={clockText('18:30')}
      aria-label={label}
      aria-invalid={text !== '' && !typed}
      bind:value={text}
      onkeydown={(event) => {
        if (event.key !== 'Enter') return
        event.preventDefault()
        if (typed) pick(typed)
      }}
    />
    {#if typed && typed !== value}
      <button type="button" class="button text" onclick={() => pick(typed)}>
        {t('picker.use', { value: clockText(typed) })}
      </button>
    {/if}
    <div class="times">
      {#each times as time (time)}
        <button
          type="button"
          aria-pressed={time === value}
          onclick={() => pick(time)}
          {@attach (element) => {
            // Only what is shown already can scroll.
            if (time === near) void tick().then(() => element.scrollIntoView({ block: 'center' }))
          }}>{clockText(time)}</button
        >
      {/each}
    </div>
  </Dropdown>
{/if}

<style>
  .times {
    width: 168px;
    height: 232px;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .times button {
    display: block;
    width: 100%;
    min-height: 38px;
    padding: 0 12px;
    border-radius: 10px;
    text-align: start;
  }

  .times button:hover {
    background: var(--hover);
  }

  .times [aria-pressed='true'] {
    background: var(--selected);
    color: var(--selected-text);
    font-weight: 600;
  }
</style>
