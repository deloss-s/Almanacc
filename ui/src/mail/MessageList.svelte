<script lang="ts">
  import { untrack } from 'svelte'
  import * as api from '../lib/api'
  import { account, accountTitle, app, attempt, mailAccounts, hasDrawer, refreshAll } from '../lib/app.svelte'
  import { fromSeconds } from '../lib/dates'
  import Dialog from '../lib/Dialog.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { dateGroup, t } from '../lib/i18n'
  import { rowAt, rowOffsets } from '../lib/layout'
  import Menu, { type MenuState } from '../lib/Menu.svelte'
  import { moveTargets, threadActions, threadMenu } from './actions'
  import { emptyTrash, key, loadMore, mail, placeName } from './mail.svelte'
  import MessageRow from './MessageRow.svelte'

  const HEADER = 40
  const EXTRA_ROWS = 6
  /** Distance to pull before the list syncs. */
  const PULL = 72

  type Row = { id: string; title: string } | { id: string; thread: api.Conversation }

  const rows = $derived.by(() => {
    const all: Row[] = []
    let group = ''
    for (const thread of mail.list) {
      const title = dateGroup(fromSeconds(thread.receivedAt))
      if (title !== group) all.push({ id: `group ${title}`, title })
      group = title
      all.push({ id: key(thread), thread })
    }
    return all
  })
  const rowHeight = $derived(app.prefs.density === 'compact' ? 56 : app.narrow ? 84 : 78)
  const offsets = $derived(rowOffsets(rows.map((row) => ('thread' in row ? rowHeight : HEADER))))

  let viewport = $state<HTMLDivElement>()
  let height = $state(0)
  let scrollTop = $state(0)
  const first = $derived(Math.max(0, rowAt(offsets, scrollTop) - EXTRA_ROWS))
  const last = $derived(Math.min(rows.length, rowAt(offsets, scrollTop + height) + EXTRA_ROWS))
  const visible = $derived(rows.slice(first, last))

  $effect(() => {
    void [mail.complete, mail.exhausted]
    if (!mail.loading && last >= rows.length - 20) untrack(() => void attempt(loadMore))
  })

  // Another mailbox starts at the top.
  $effect(() => {
    void [mail.mailbox, mail.accountId, mail.query]
    viewport?.scrollTo({ top: 0 })
  })

  // Keep the row that the keyboard opened in view.
  $effect(() => {
    const open = mail.open
    if (!open || !viewport) return
    untrack(() => {
      const index = rows.findIndex((row) => row.id === key(open))
      if (index < 0 || !viewport) return
      const top = offsets[index] ?? 0
      if (top < viewport.scrollTop) viewport.scrollTo({ top: top - HEADER })
      else if (top + rowHeight > viewport.scrollTop + height)
        viewport.scrollTo({ top: top + rowHeight - height + 8 })
    })
  })

  let menu = $state<MenuState>()
  /** The question before the trash is emptied. */
  let asking = $state(false)

  function openMenu(event: MouseEvent, thread: api.Conversation) {
    event.preventDefault()
    if (local) return
    const id = key(thread)
    if (hasDrawer()) {
      // A long press starts the selection.
      if (!mail.checked.includes(id)) mail.checked = [...mail.checked, id]
      return
    }
    const threads = mail.checked.includes(id) ? checked : [thread]
    const at = { x: event.clientX, y: event.clientY }
    menu = {
      ...at,
      items: threadMenu(threads, () => (menu = { ...at, items: moveTargets(threads) })),
    }
  }

  function openMove(event: MouseEvent) {
    menu = { x: event.clientX, y: event.clientY, items: moveTargets(checked) }
  }

  /** Whether the list has been on the screen for a moment. A new one just appears. */
  let settled = $state(false)
  $effect(() => {
    void [mail.mailbox, mail.accountId, mail.query, rowHeight]
    settled = false
    const timer = setTimeout(() => (settled = true), 400)
    return () => clearTimeout(timer)
  })

  /** Drafts and waiting messages can only be opened. */
  const local = $derived(['drafts', 'outbox'].includes(mail.mailbox) && !mail.query)
  const checked = $derived(mail.list.filter((item) => mail.checked.includes(key(item))))

  /** Accounts that were removed or switched off do not count. */
  const remaining = $derived(
    mailAccounts().reduce((sum, account) => sum + (app.remaining[account.id] ?? 0), 0),
  )

  let pull = $state(0)
  let pullStart: number | undefined

  function ontouchmove(event: TouchEvent) {
    const y = event.touches[0]?.clientY ?? 0
    if (scrollTop > 0 || !hasDrawer()) pullStart = undefined
    else pull = Math.max(0, Math.min(PULL * 1.4, (y - (pullStart ??= y)) / 2))
  }

  function ontouchend() {
    if (pull >= PULL) void refreshAll()
    pull = 0
    pullStart = undefined
  }
</script>

<section class="surface list" aria-label={t('mail.list')}>
  <header>
    {#if checked.length > 0}
      <IconButton icon="close" label={t('action.clear')} onclick={() => (mail.checked = [])} />
      <strong>{checked.length}</strong>
      <span class="space"></span>
      {#if !local}
        {#each threadActions(checked).filter((item) => item.id !== 'spam') as item (item.id)}
          <IconButton icon={item.icon} label={item.label} onclick={item.run} />
        {/each}
        <IconButton icon="move" label={t('action.move')} onclick={openMove} />
      {/if}
    {:else}
      <h1>
        {mail.query ? t('mail.results') : placeName(mail.mailbox)}
        {#if !mail.query && mailAccounts().length > 1}
          <small>{accountTitle(account(mail.accountId ?? 0))}</small>
        {/if}
      </h1>
      <span class="space"></span>
      {#if mail.mailbox === 'trash' && !mail.query && mail.list.length > 0}
        <button type="button" class="button empty-trash" onclick={() => (asking = true)}>
          <Icon name="trash" size={20} />
          {t('trash.empty')}
        </button>
      {/if}
    {/if}
  </header>
  {#if mail.serverSearch}
    <p class="status" role="status">
      {t(mail.serverSearch === 'running' ? 'mail.searching' : 'mail.searchFailed')}
    </p>
  {/if}
  {#if remaining > 0 && !mail.query}
    <p class="status" role="status">{t('mail.remaining', { count: remaining })}</p>
  {/if}
  {#if pull > 0}
    <div class="pull" style:height={`${pull}px`} style:opacity={pull / PULL}>
      <Icon name="sync" />
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="rows"
    bind:this={viewport}
    bind:clientHeight={height}
    onscroll={(event) => (scrollTop = event.currentTarget.scrollTop)}
    {ontouchmove}
    {ontouchend}
    ontouchcancel={ontouchend}
  >
    {#if rows.length === 0 && !mail.loading}
      <p class="empty">{t(mail.query ? 'mail.notFound' : 'mail.empty')}</p>
    {/if}
    <div class={['all', { settled }]} role="list" style:height={`${offsets.at(-1)}px`}>
      {#each visible as row, index (row.id)}
        <div
          class="slot"
          role="listitem"
          style:transform={`translateY(${offsets[first + index]}px)`}
          style:height={`${'thread' in row ? rowHeight : HEADER}px`}
        >
          {#if 'thread' in row}
            <MessageRow
              thread={row.thread}
              oncontextmenu={(event) => openMenu(event, row.thread)}
            />
          {:else}
            <h2>{row.title}</h2>
          {/if}
        </div>
      {/each}
    </div>
  </div>
</section>

{#key menu}
  {#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}
{/key}

{#if asking}
  <Dialog label={t('trash.empty')} width={400} onclose={() => (asking = false)}>
    <div class="question">
      <h3>{t('trash.question')}</h3>
      <p>{t('trash.text', { account: accountTitle(account(mail.accountId ?? 0)) })}</p>
      <footer>
        <button type="button" class="button text" onclick={() => (asking = false)}
          >{t('action.cancel')}</button
        >
        <button
          type="button"
          class="button final"
          onclick={() => {
            asking = false
            void emptyTrash()
          }}>{t('trash.empty')}</button
        >
      </footer>
    </div>
  </Dialog>
{/if}

<style>
  .empty-trash {
    padding: 0 14px 0 10px;
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    color: var(--danger);
  }

  .question {
    display: grid;
    gap: 12px;
  }

  h3 {
    font-size: 20px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .final {
    background: var(--danger);
    color: var(--surface-1);
  }

  .list {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  header {
    display: flex;
    align-items: center;
    height: 54px;
    padding: 0 10px 0 20px;
  }

  header:has(strong) {
    padding-left: 10px;
  }

  h1 {
    overflow: hidden;
    font-weight: 500;
    font-size: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  h1 small {
    margin-left: 6px;
    color: var(--text-2);
    font-weight: 400;
    font-size: 13px;
  }

  .space {
    flex: 1;
  }

  .rows {
    flex: 1;
    min-height: 0;
    overflow: hidden auto;
    /* `contain` would still stretch the list on Android. */
    overscroll-behavior: none;
  }

  .all {
    position: relative;
  }

  .slot {
    position: absolute;
    inset: 0 0 auto;
  }

  /* The others move up into the place of a message that has left. */
  .settled .slot {
    transition: transform 0.28s var(--ease);
  }

  h2 {
    padding: 12px 20px 0;
    color: var(--text-2);
    font-weight: 600;
    font-size: 12px;
  }

  .status {
    padding: 0 24px 8px;
    color: var(--text-2);
    font-size: 13px;
  }

  .pull {
    display: grid;
    flex: none;
    place-items: center;
    color: var(--primary);
  }


  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .rows {
      padding-bottom: 88px;
    }
  }
</style>
