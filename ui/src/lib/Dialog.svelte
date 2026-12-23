<script lang="ts">
  import type { Snippet } from 'svelte'
  import { backCloses } from './layers.svelte'

  interface Props {
    label: string
    onclose: () => void
    width?: number
    children: Snippet
  }

  let { label, onclose, width = 460, children }: Props = $props()
  let dialog = $state<HTMLDialogElement>()

  // A native modal dialog keeps the focus inside and returns it afterwards.
  $effect(() => dialog?.showModal())
  backCloses(
    () => true,
    () => onclose(),
  )
</script>

<dialog
  bind:this={dialog}
  aria-label={label}
  style:max-width={`${width}px`}
  oncancel={(event) => {
    event.preventDefault()
    onclose()
  }}
  onclick={(event) => event.target === dialog && onclose()}
>
  <div class="content">{@render children()}</div>
</dialog>

<style>
  dialog {
    width: calc(100% - 32px);
    max-height: min(760px, calc(100% - 48px));
    padding: 0;
    border: 0;
    border-radius: 28px;
    background: var(--surface-raised);
    color: var(--text);
    box-shadow: var(--shadow-3);
  }

  dialog[open] {
    animation: pop 0.24s var(--ease);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.36);
    animation: appear 0.2s ease-out;
  }

  .content {
    padding: 20px;
  }
</style>
