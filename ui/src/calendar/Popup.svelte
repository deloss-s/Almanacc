<!-- A card next to what was clicked. On a phone it comes from the bottom. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { app } from '../lib/app.svelte'
  import { backCloses } from '../lib/layers.svelte'

  interface Props {
    x: number
    y: number
    label: string
    onclose: () => void
    children: Snippet
  }

  let { x, y, label, onclose, children }: Props = $props()

  let element = $state<HTMLDivElement>()
  let width = $state(0)
  let height = $state(0)

  $effect(() => {
    const before = document.activeElement
    element?.querySelector<HTMLElement>('input, button')?.focus()
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus()
    }
  })
  backCloses(
    () => true,
    () => onclose(),
  )

  const fit = (value: number, size: number, space: number) =>
    `${Math.max(12, Math.min(value, space - size - 12))}px`
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="cover" onclick={onclose}></div>
<div
  class={['popover', { sheet: app.narrow }]}
  role="dialog"
  tabindex="-1"
  aria-label={label}
  bind:this={element}
  bind:offsetWidth={width}
  bind:offsetHeight={height}
  style:left={app.narrow ? undefined : fit(x + 12, width, window.innerWidth)}
  style:top={app.narrow ? undefined : fit(y - 24, height, window.innerHeight)}
  onkeydown={(key) => {
    key.stopPropagation()
    if (key.key === 'Escape') onclose()
  }}
>
  {@render children()}
</div>

<style>
  .cover {
    position: fixed;
    inset: 0;
    z-index: 40;
  }

  .popover {
    position: fixed;
    z-index: 41;
    width: 420px;
    max-width: calc(100% - 24px);
    max-height: calc(100% - 24px);
    padding: 10px 14px 18px 20px;
    overflow-y: auto;
    border-radius: 24px;
    outline: 0;
    background: var(--surface-raised);
    box-shadow: var(--shadow-3);
    animation: pop 0.2s var(--ease);
    user-select: text;
    -webkit-user-select: text;
  }

  .popover.sheet {
    inset: auto 0 0;
    width: 100%;
    max-width: none;
    padding-bottom: calc(24px + var(--inset-bottom));
    border-radius: 28px 28px 0 0;
    animation: sheet 0.28s var(--ease);
  }

  .cover:has(+ .sheet) {
    background: rgb(0 0 0 / 0.36);
    animation: appear 0.2s ease-out;
  }

  /* What the cards of events and tasks have in common: a column of icons and a column of text. */
  .popover :global(> header) {
    display: flex;
    justify-content: flex-end;
    gap: 2px;
  }

  .popover :global(> .line) {
    display: grid;
    grid-template-columns: 24px minmax(0, 1fr);
    gap: 0 14px;
    margin-top: 12px;
    padding-right: 8px;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }

  .popover :global(> .line > svg) {
    justify-self: center;
    color: var(--text-2);
  }

  .popover :global(h2) {
    font-size: 22px;
    line-height: 1.27;
  }

  .popover :global(.when) {
    margin-top: 2px;
    color: var(--text-2);
  }
</style>
