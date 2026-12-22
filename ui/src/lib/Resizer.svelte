<script lang="ts">
  interface Props {
    label: string
    value: number
    min: number
    max: number
    /** The panel is to the right of the handle. */
    reversed?: boolean
  }

  let { label, value = $bindable(), min, max, reversed = false }: Props = $props()

  const set = (next: number) => (value = Math.round(Math.max(min, Math.min(max, next))))

  function onpointerdown(event: PointerEvent & { currentTarget: HTMLElement }) {
    const handle = event.currentTarget
    const from = event.clientX
    const before = value
    handle.setPointerCapture(event.pointerId)
    handle.onpointermove = (move) => set(before + (move.clientX - from) * (reversed ? -1 : 1))
    handle.onpointerup = handle.onpointercancel = () => (handle.onpointermove = null)
  }

  function onkeydown(event: KeyboardEvent) {
    const step = { ArrowLeft: -16, ArrowRight: 16 }[event.key]
    if (!step) return
    event.preventDefault()
    set(value + (reversed ? -step : step))
  }
</script>

<!-- A focusable separator is a widget: https://www.w3.org/TR/wai-aria-1.2/#separator -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  role="separator"
  tabindex="0"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuenow={value}
  aria-valuemin={min}
  aria-valuemax={max}
  {onpointerdown}
  {onkeydown}
></div>

<style>
  div {
    position: relative;
    flex: none;
    width: 12px;
    cursor: col-resize;
    touch-action: none;
  }

  div::after {
    content: '';
    position: absolute;
    inset: 0;
    width: 4px;
    height: 40px;
    margin: auto;
    border-radius: 2px;
    background: var(--outline);
    opacity: 0;
    transition: opacity 0.15s;
  }

  div:hover::after,
  div:focus-visible::after {
    opacity: 1;
  }

  div:focus-visible {
    outline: none;
  }
</style>
