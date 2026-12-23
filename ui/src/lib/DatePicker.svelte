<!-- A button with a day. It opens a month, where the day can also be typed. -->
<script lang="ts">
  import { fromIso, parseDay } from './dates'
  import Dropdown from './Dropdown.svelte'
  import { formats, t } from './i18n'
  import MonthPicker from './MonthPicker.svelte'

  interface Props {
    value: string | null
    label: string
    onchange: (value: string) => void
    /** What the button says without a day. */
    placeholder?: string
    /** Looks like a chip in a line of text, not like a field of a form. */
    chip?: boolean
  }

  let { value, label, onchange, placeholder, chip }: Props = $props()
  let button = $state<HTMLButtonElement>()
  let isOpen = $state(false)
  let text = $state('')
  const typed = $derived(parseDay(text))

  function pick(day: string) {
    isOpen = false
    if (day !== value) onchange(day)
  }
</script>

<button
  type="button"
  class={['picker', { chip }]}
  aria-label={value ? `${label}: ${formats.fullDay(fromIso(value))}` : label}
  aria-haspopup="dialog"
  bind:this={button}
  onclick={() => {
    text = value ?? ''
    isOpen = true
  }}
>
  {value ? (chip ? formats.fullDay(fromIso(value)) : value) : (placeholder ?? 'yyyy-mm-dd')}
</button>

{#if isOpen && button}
  <Dropdown anchor={button} {label} onclose={() => (isOpen = false)}>
    <input
      type="text"
      inputmode="numeric"
      autocomplete="off"
      maxlength="10"
      placeholder="yyyy-mm-dd"
      aria-label={label}
      aria-invalid={text !== '' && !typed}
      bind:value={text}
      onkeydown={(event) => {
        if (event.key !== 'Enter') return
        event.preventDefault()
        if (typed) pick(typed)
      }}
    />
    <div class="month">
      <MonthPicker
        selected={fromIso(typed ?? value ?? formats.day(new Date()))}
        onpick={(day) => pick(formats.day(day))}
      />
    </div>
    {#if typed && typed !== value}
      <button type="button" class="button text" onclick={() => pick(typed)}>
        {t('picker.use', { value: typed })}
      </button>
    {/if}
  </Dropdown>
{/if}

<style>
  .month {
    width: 252px;
  }
</style>
