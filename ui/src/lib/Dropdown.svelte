<!-- A panel below the button that opened it, or above it when there is no room. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { backCloses } from './layers.svelte'

  interface Props {
    anchor: HTMLElement
    label: string
    onclose: () => void
    children: Snippet
  }

  let { anchor, label, onclose, children }: Props = $props()
  let layer = $state<HTMLDivElement>()
  let element = $state<HTMLDivElement>()
  let width = $state(0)
  let height = $state(0)
  let innerWidth = $state(window.innerWidth)
  let innerHeight = $state(window.innerHeight)

  const box = $derived.by(() => {
    // The keyboard of a phone moves the button.
    void innerHeight
    return anchor.getBoundingClientRect()
  })
  const left = $derived(Math.max(8, Math.min(box.left, innerWidth - width - 8)))
  const top = $derived.by(() => {
    if (box.bottom + 4 + height <= innerHeight - 8) return box.bottom + 4
    if (box.top - 4 - height >= 8) return box.top - 4 - height
    return Math.max(8, innerHeight - height - 8)
  })

  backCloses(
    () => true,
    () => onclose(),
  )

  $effect(() => {
    layer?.showPopover()
    // On a phone the keyboard would cover what can be tapped.
    const isTouch = matchMedia('(pointer: coarse)').matches
    if (isTouch) element?.focus()
    else element?.querySelector('input')?.select()
    return () => {
      if (anchor.isConnected) anchor.focus()
    }
  })

  function onkeydown(event: KeyboardEvent) {
    event.stopPropagation()
    if (event.key !== 'Escape') return
    event.preventDefault()
    onclose()
  }
</script>

<svelte:window bind:innerWidth bind:innerHeight />

<div class="layer" popover="manual" bind:this={layer}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="cover" onclick={onclose}></div>
  <div
    class="panel"
    role="dialog"
    aria-label={label}
    tabindex="-1"
    bind:this={element}
    bind:offsetWidth={width}
    bind:offsetHeight={height}
    style:left={`${left}px`}
    style:top={`${top}px`}
    {onkeydown}
  >
    {@render children()}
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
  }

  .panel {
    position: fixed;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: calc(100% - 16px);
    padding: 12px;
    overflow: auto;
    border: 1px solid var(--outline-variant);
    border-radius: 18px;
    outline: 0;
    background: var(--surface-raised);
    box-shadow: var(--shadow-3);
    animation: pop 0.12s var(--ease);
  }

  .panel :global(> input) {
    width: 100%;
    min-height: 40px;
    padding: 0 12px;
    border: 1px solid var(--outline);
    border-radius: 12px;
    background: transparent;
    font-size: max(14px, var(--input-size, 14px));
  }

  .panel :global(> input[aria-invalid='true']) {
    border-color: var(--danger);
  }

  @media (pointer: coarse) {
    .panel :global(> input) {
      min-height: 44px;
      --input-size: 16px;
    }
  }
</style>
