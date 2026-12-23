<!-- A list whose rows can be dragged to another place by a handle, or moved with the arrow keys. -->
<script lang="ts" generics="T">
  import { flushSync, type Snippet } from 'svelte'
  import Icon from './Icon.svelte'
  import { t } from './i18n'
  import { isCalm } from './motion'

  interface Props {
    items: T[]
    /** What the handle moves, for screen readers. */
    name: (item: T) => string
    fixed?: boolean
    /** Must change `items` at once. */
    onmove: (from: number, to: number) => void
    row: Snippet<[T, number]>
  }

  let { items, name, fixed = false, onmove, row }: Props = $props()

  let list = $state<HTMLUListElement>()
  const canMove = $derived(!fixed && items.length > 1)
  let dragged = $state<number>()

  const rows = () => [...(list?.children ?? [])] as HTMLElement[]
  const place = (element: HTMLElement | undefined, y: number) => {
    if (element) element.style.transform = y ? `translate3d(0, ${y}px, 0)` : ''
  }

  function begin(down: PointerEvent, from: number) {
    if (down.button !== 0 || dragged !== undefined) return
    down.preventDefault()
    const handle = down.currentTarget as HTMLElement
    handle.setPointerCapture(down.pointerId)
    const all = rows()
    const boxes = all.map((element) => element.getBoundingClientRect())
    const own = boxes[from]
    const mine = all[from]
    if (!own || !mine) return
    const gap = boxes[1] && boxes[0] ? boxes[1].top - boxes[0].bottom : 0
    const least = (boxes[0]?.top ?? 0) - own.top
    const most = (boxes.at(-1)?.bottom ?? 0) - own.bottom
    let to = from
    let y = 0
    dragged = from
    navigator.vibrate?.(12)

    const move = (event: PointerEvent) => {
      y = Math.max(least - 8, Math.min(most + 8, event.clientY - down.clientY))
      place(mine, y)
      const middle = own.top + own.height / 2 + y
      const next = boxes.findIndex((box) => middle < box.bottom + gap / 2)
      const now = next < 0 ? boxes.length - 1 : next
      if (now === to) return
      to = now
      navigator.vibrate?.(5)
      all.forEach((element, index) => {
        if (index === from) return
        const isPassed = from < index ? index <= to : index >= to
        const way = own.height + gap
        place(element, isPassed ? (from < index ? -way : way) : 0)
      })
    }

    const end = async (event: PointerEvent) => {
      handle.removeEventListener('pointermove', move)
      handle.removeEventListener('pointerup', end)
      handle.removeEventListener('pointercancel', end)
      if (event.type === 'pointercancel') {
        to = from
        for (const element of all) if (element !== mine) place(element, 0)
      }
      // The free place, between those that have moved aside.
      const target = boxes[to]
      const free = !target ? 0 : from < to ? target.bottom - own.bottom : target.top - own.top
      place(mine, free)
      if (!isCalm() && y !== free)
        await mine.animate(
          [{ transform: `translate3d(0, ${y}px, 0)` }, { transform: `translate3d(0, ${free}px, 0)` }],
          { duration: 180, easing: 'cubic-bezier(0.2, 0, 0, 1)' },
        ).finished
      // The rows get their new contents in the same moment in which they go back, so nothing jumps.
      list?.classList.add('still')
      if (to !== from) onmove(from, to)
      dragged = undefined
      flushSync()
      for (const element of all) place(element, 0)
      void list?.offsetHeight
      list?.classList.remove('still')
    }

    handle.addEventListener('pointermove', move)
    handle.addEventListener('pointerup', end)
    handle.addEventListener('pointercancel', end)
  }

  function onkeydown(event: KeyboardEvent, from: number) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (!step) return
    event.preventDefault()
    event.stopPropagation()
    const to = from + step
    if (to < 0 || to >= items.length) return
    onmove(from, to)
    flushSync()
    rows()[to]?.querySelector<HTMLElement>('.handle')?.focus()
  }
</script>

<ul bind:this={list} class={{ moving: dragged !== undefined }}>
  {#each items as item, index (index)}
    <li class={{ dragged: dragged === index }}>
      {#if canMove}
        <button
          type="button"
          class="handle"
          aria-label={t('action.drag', { name: name(item) })}
          title={t('action.drag', { name: name(item) })}
          onpointerdown={(event) => begin(event, index)}
          onkeydown={(event) => onkeydown(event, index)}
        >
          <Icon name="drag" size={20} />
        </button>
      {/if}
      <div class="row">{@render row(item, index)}</div>
    </li>
  {/each}
</ul>

<style>
  li {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: 14px;
  }

  .moving li:not(.dragged) {
    transition: transform 0.2s var(--ease);
  }

  ul:global(.still) li {
    transition: none !important;
  }

  .dragged {
    z-index: 1;
    background: var(--surface-raised);
    box-shadow: var(--shadow-3);
  }

  .handle {
    display: grid;
    flex: none;
    place-items: center;
    width: 32px;
    height: 44px;
    border-radius: 10px;
    color: var(--text-3);
    cursor: grab;
    touch-action: none;
  }

  .handle:hover {
    background: var(--hover);
  }

  .dragged .handle {
    cursor: grabbing;
  }

  .row {
    flex: 1;
    min-width: 0;
  }
</style>
