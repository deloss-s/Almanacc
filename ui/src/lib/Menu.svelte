<script lang="ts" module>
  import type { IconName } from './icons'

  export interface MenuItem {
    icon: IconName
    label: string
    run: () => unknown
  }

  export interface MenuState {
    x: number
    y: number
    items: MenuItem[]
  }
</script>

<script lang="ts">
  import Icon from './Icon.svelte'
  import { backCloses } from './layers.svelte'

  let { menu, onclose }: { menu: MenuState; onclose: () => void } = $props()
  let layer = $state<HTMLDivElement>()
  let element = $state<HTMLDivElement>()
  let width = $state(0)
  let height = $state(0)

  backCloses(
    () => true,
    () => onclose(),
  )

  $effect(() => {
    // Above everything. A dialog would cut off a menu that is larger than the dialog.
    layer?.showPopover()
    const before = document.activeElement
    element?.querySelector('button')?.focus()
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus()
    }
  })

  function onkeydown(event: KeyboardEvent) {
    event.stopPropagation()
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault()
      onclose()
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (!step || !element) return
    event.preventDefault()
    const buttons = [...element.querySelectorAll('button')]
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement)
    buttons.at((index + step) % buttons.length)?.focus()
  }
</script>

<svelte:window onblur={onclose} onresize={onclose} />

<div class="layer" popover="manual" bind:this={layer}>
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="cover"
  onclick={onclose}
  oncontextmenu={(event) => {
    event.preventDefault()
    onclose()
  }}
></div>
<div
  class="menu"
  role="menu"
  tabindex="-1"
  bind:this={element}
  bind:offsetWidth={width}
  bind:offsetHeight={height}
  style:left={`${Math.max(8, Math.min(menu.x, window.innerWidth - width - 8))}px`}
  style:top={`${Math.max(8, Math.min(menu.y, window.innerHeight - height - 8))}px`}
  {onkeydown}
>
  {#each menu.items as item (item.label)}
    <button
      type="button"
      role="menuitem"
      onclick={() => {
        onclose()
        item.run()
      }}
    >
      <Icon name={item.icon} size={20} />
      {item.label}
    </button>
  {/each}
</div>
</div>

<style>
  .layer {
    width: 100%;
    height: 100%;
    max-width: none;
    max-height: none;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
  }

  .cover {
    position: fixed;
    inset: 0;
    z-index: 50;
  }

  .menu {
    position: fixed;
    z-index: 51;
    min-width: 200px;
    max-height: calc(100% - 16px);
    overflow: auto;
    padding: 8px;
    border-radius: 16px;
    background: var(--surface-raised);
    box-shadow: var(--shadow-3);
    animation: pop 0.18s var(--ease);
  }

  button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 40px;
    padding: 0 12px;
    border-radius: 10px;
    text-align: start;
  }

  button:hover,
  button:focus-visible {
    background: var(--hover);
  }

  button :global(svg) {
    color: var(--text-2);
  }
</style>
