<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { Account } from '../lib/api'
  import { accountTitle, app, problemText } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'

  interface Props {
    account: Account
    /** The addresses of the accounts that are folded up in this panel. */
    closed: string[]
    /** What the title shows at its end. */
    end?: Snippet<[open: boolean]>
    /** A right click, a tap with two fingers or a long press on the title. */
    oncontextmenu?: (event: MouseEvent) => void
    children: Snippet
  }

  let { account, closed = $bindable(), end, oncontextmenu, children }: Props = $props()

  const open = $derived(!closed.includes(account.address))
  const id = $props.id()

  const toggle = () =>
    (closed = open
      ? [...closed, account.address]
      : closed.filter((other) => other !== account.address))
</script>

<!-- One account in a side panel, with everything that belongs to it. -->
<section aria-labelledby="{id}-title">
  <h2>
    <button
      type="button"
      class="title"
      title={account.address}
      aria-expanded={open}
      aria-controls="{id}-content"
      onclick={toggle}
      {oncontextmenu}
    >
      <span class={['arrow', { open }]}><Icon name="right" size={20} /></span>
      <span class="dot" style:background={account.color}></span>
      <span class="name" id="{id}-title">{accountTitle(account)}</span>
      {#if account.problem && !open}
        <span class="warning" role="img" aria-label={problemText(account.problem, account.kind)}>
          <Icon name="warning" size={16} />
        </span>
      {/if}
    </button>
    {@render end?.(open)}
  </h2>
  <div id="{id}-content" class="content" hidden={!open}>
    {#if open}
      {#if account.problem}
        <button type="button" class="problem" onclick={() => (app.accountOpen = { account })}>
          <Icon name="warning" size={16} />{problemText(account.problem, account.kind)}
        </button>
      {/if}
      {@render children()}
    {/if}
  </div>
</section>

<style>
  section {
    flex: none;
  }

  h2 {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 10px;
    border-radius: 18px;
    font-size: 14px;
  }

  h2:hover {
    background: var(--hover);
  }

  .title {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 38px;
    padding-left: 8px;
    font-weight: 600;
    text-align: start;
  }

  .arrow {
    display: grid;
    color: var(--text-2);
    transition: transform 0.15s var(--ease);
  }

  .arrow.open {
    transform: rotate(90deg);
  }

  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .content {
    padding: 2px 0 8px 12px;
  }

  .warning {
    display: grid;
    color: var(--danger);
  }

  .problem {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 14px 6px;
    color: var(--danger);
    font-size: 12px;
    text-align: start;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .title {
      height: 48px;
    }

    h2 {
      border-radius: 24px;
    }
  }
</style>
