<script lang="ts">
  import * as api from '../lib/api'
  import { attempt } from '../lib/app.svelte'

  let { label, value = $bindable() }: { label: string; value: string } = $props()

  const id = $props.id()
  let suggestions = $state<api.Recipient[]>([])
  let active = $state(0)

  const lastPart = (text: string) => text.slice(text.lastIndexOf(',') + 1).trim()

  async function suggest() {
    const text = lastPart(value)
    if (text.length < 2) {
      suggestions = []
      return
    }
    await attempt(async () => {
      const found = await api.recipients(text, 5)
      if (text !== lastPart(value)) return
      suggestions = found
      active = 0
    })
  }

  function pick(contact: api.Recipient) {
    const before = value.slice(0, value.lastIndexOf(',') + 1)
    value = `${before}${before ? ' ' : ''}${contact.address}, `
    suggestions = []
  }

  function onkeydown(event: KeyboardEvent) {
    if (suggestions.length === 0) return
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    const chosen = suggestions[active]
    if (step) active = (active + step + suggestions.length) % suggestions.length
    else if (event.key === 'Escape') suggestions = []
    else if (chosen && (event.key === 'Enter' || event.key === 'Tab')) pick(chosen)
    else return
    event.preventDefault()
    event.stopPropagation()
  }
</script>

<div class="address">
  <label for={id}>{label}</label>
  <input
    {id}
    type="text"
    inputmode="email"
    autocomplete="off"
    autocapitalize="off"
    spellcheck="false"
    role="combobox"
    aria-expanded={suggestions.length > 0}
    aria-controls={`${id}-list`}
    aria-activedescendant={suggestions.length > 0 ? `${id}-${active}` : undefined}
    bind:value
    oninput={suggest}
    onblur={() => (suggestions = [])}
    {onkeydown}
  />
  <div
    class={['suggestions', { shown: suggestions.length > 0 }]}
    role="listbox"
    id={`${id}-list`}
    aria-label={label}
  >
    {#each suggestions as contact, index (contact.address)}
      <!-- The keyboard goes through the input. Pressing must not take the focus from it. -->
      <div
        id={`${id}-${index}`}
        role="option"
        tabindex="-1"
        aria-selected={index === active}
        onpointerdown={(event) => {
          event.preventDefault()
          pick(contact)
        }}
      >
        {contact.name} <span>{contact.address}</span>
      </div>
    {/each}
  </div>
</div>

<style>
  .address {
    position: relative;
    display: flex;
    align-items: center;
    flex: 1;
    min-width: 0;
  }

  label {
    flex: none;
    width: 64px;
    color: var(--text-2);
  }

  input {
    flex: 1;
    min-width: 0;
    height: 44px;
    border: 0;
    outline: 0;
    background: none;
  }

  .suggestions {
    display: none;
  }

  .suggestions.shown {
    position: absolute;
    top: 100%;
    left: 52px;
    z-index: 5;
    display: block;
    min-width: 280px;
    padding: 6px;
    border-radius: 14px;
    background: var(--surface-raised);
    box-shadow: var(--shadow-3);
  }

  [role='option'] {
    padding: 10px 12px;
    border-radius: 10px;
    cursor: pointer;
  }

  [role='option']:hover,
  [aria-selected='true'] {
    background: var(--hover);
  }

  span {
    color: var(--text-2);
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    input {
      font-size: 16px;
    }
  }
</style>
