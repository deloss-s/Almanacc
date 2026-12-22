<script lang="ts">
  import type { Conversation } from '../lib/api'
  import { account, app, hasDrawer } from '../lib/app.svelte'
  import { fromSeconds } from '../lib/dates'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { formatDate, formats, t } from '../lib/i18n'
  import { runSwipe, SWIPES, threadActions } from './actions'
  import { key, mail, open, toggleStar } from './mail.svelte'

  interface Props {
    thread: Conversation
    oncontextmenu: (event: MouseEvent) => void
  }

  let { thread, oncontextmenu }: Props = $props()

  const outgoing = $derived(['sent', 'drafts', 'outbox'].includes(mail.mailbox) && !mail.query)
  const name = $derived(
    outgoing
      ? t('mail.to', { name: thread.recipients || '…' })
      : thread.senderName || thread.senderAddress,
  )
  const checked = $derived(mail.checked.includes(key(thread)))
  const date = $derived(fromSeconds(thread.receivedAt))
  const quick = $derived(
    threadActions([thread]).filter((item) => ['archive', 'trash', 'read'].includes(item.id)),
  )

  function toggle() {
    mail.checked = checked
      ? mail.checked.filter((item) => item !== key(thread))
      : [...mail.checked, key(thread)]
  }

  /** Distance that a swipe must travel before it acts. */
  const SWIPE = 90
  let offset = $state(0)
  let start: { x: number; y: number } | undefined
  let direction: 'horizontal' | 'vertical' | undefined
  const swipe = $derived(offset > 0 ? app.prefs.swipeRight : app.prefs.swipeLeft)

  function ontouchstart(event: TouchEvent) {
    const touch = event.touches[0]
    if (!hasDrawer() || outgoing || !touch || event.touches.length > 1) return
    start = { x: touch.clientX, y: touch.clientY }
    direction = undefined
  }

  function ontouchmove(event: TouchEvent) {
    const touch = event.touches[0]
    if (!start || !touch) return
    const x = touch.clientX - start.x
    const y = touch.clientY - start.y
    if (!direction && Math.hypot(x, y) > 10) {
      direction = Math.abs(x) > Math.abs(y) * 1.5 ? 'horizontal' : 'vertical'
    }
    if (direction === 'horizontal') offset = x
  }

  function ontouchend() {
    if (Math.abs(offset) > SWIPE && swipe !== 'none') runSwipe(swipe, thread)
    start = undefined
    offset = 0
  }
</script>

<div
  class={['row', app.prefs.density, { unread: thread.unread, checked, moving: offset !== 0 }]}
  role="group"
  aria-label={thread.subject}
  {oncontextmenu}
  {ontouchstart}
  {ontouchmove}
  {ontouchend}
  ontouchcancel={ontouchend}
>
  {#if offset !== 0 && swipe !== 'none'}
    <div class={['swipe', { left: offset < 0, ready: Math.abs(offset) > SWIPE }]}>
      <Icon name={SWIPES[swipe].icon} />
    </div>
  {/if}
  <div
    class="card"
    data-current={mail.open && key(mail.open) === key(thread)}
    style:transform={offset ? `translateX(${offset}px)` : undefined}
  >
    <button
      type="button"
      class="open"
      aria-label={t('mail.open', { name, subject: thread.subject })}
      onclick={() => (hasDrawer() && mail.checked.length > 0 ? toggle() : open(thread))}
    ></button>
    <button
      type="button"
      class="avatar"
      role="checkbox"
      aria-checked={checked}
      aria-label={t('action.select')}
      style:--account={account(thread.accountId)?.color}
      onclick={toggle}
    >
      <span class="initial">{name.replace(/^To: /, '').charAt(0).toUpperCase()}</span>
      <span class="tick"><Icon name="check" size={18} /></span>
    </button>
    <div class="text">
      <div class="top">
        <span class="name">{name}</span>
        {#if thread.messageCount > 1}<span class="messages">{thread.messageCount}</span>{/if}
        <time datetime={date.toISOString()} title={formats.full(date)}>{formatDate(date)}</time>
      </div>
      <div class="subject">
        <span>{thread.subject || t('mail.noSubject')}</span>
        {#if thread.hasAttachments}
          <span role="img" aria-label={t('mail.attachment')}><Icon name="attach" size={16} /></span>
        {/if}
      </div>
      <div class="snippet">{thread.snippet}</div>
    </div>
    <div class="star">
      <IconButton
        icon={thread.starred ? 'star' : 'starOutline'}
        label={t(thread.starred ? 'action.unstar' : 'action.star')}
        accent={thread.starred}
        onclick={() => toggleStar(thread)}
      />
    </div>
    {#if !hasDrawer() && mail.mailbox !== 'drafts'}
      <div class="quick">
        {#each quick as item (item.id)}
          <IconButton icon={item.icon} label={item.label} onclick={item.run} />
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .row {
    position: relative;
    height: 100%;
    padding: 1px 8px;
  }

  .card {
    position: relative;
    display: grid;
    grid-template-columns: 40px minmax(0, 1fr);
    gap: 12px;
    height: 100%;
    padding: 10px 12px 0;
    border-radius: 16px;
    background: var(--surface-1);
  }

  .row:not(.moving) .card {
    transition: transform 0.2s var(--ease);
  }

  .card:hover {
    background: linear-gradient(var(--hover), var(--hover)), var(--surface-1);
  }

  .checked .card {
    background: var(--surface-3);
  }

  .card[data-current='true'] {
    background: var(--selected);
    color: var(--selected-text);
  }

  .open {
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }

  .open:focus-visible {
    outline-offset: -2px;
  }

  .avatar {
    position: relative;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--account) 20%, var(--surface-1));
    color: color-mix(in srgb, var(--account) 60%, var(--text));
    font-weight: 600;
    font-size: 16px;
  }

  .tick {
    display: none;
  }

  .avatar:hover .initial,
  .avatar:focus-visible .initial,
  .checked .initial {
    display: none;
  }

  .avatar:hover .tick,
  .avatar:focus-visible .tick,
  .checked .tick {
    display: grid;
    place-items: center;
  }

  .checked .avatar {
    background: var(--primary);
    color: var(--on-primary);
  }

  .text {
    min-width: 0;
    pointer-events: none;
  }

  .top,
  .subject {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .name,
  .subject > span:first-child,
  .snippet {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .messages {
    color: var(--text-3);
    font-size: 12px;
  }

  time {
    flex: none;
    margin-left: auto;
    color: var(--text-2);
    font-size: 12px;
  }

  .subject {
    padding-right: 34px;
  }

  .subject :global(svg) {
    display: block;
    color: var(--text-3);
  }

  .snippet {
    padding-right: 34px;
    color: var(--text-2);
    font-size: 13px;
  }

  .card[data-current='true'] :is(.snippet, time, .messages) {
    color: inherit;
  }

  .unread :is(.name, .subject, time) {
    font-weight: 700;
  }

  .unread time {
    color: var(--primary);
  }

  .star {
    position: absolute;
    right: 2px;
    bottom: 4px;
  }

  .quick {
    position: absolute;
    top: 2px;
    right: 4px;
    display: flex;
    border-radius: 20px;
    background: var(--surface-raised);
    box-shadow: var(--shadow-1);
    opacity: 0;
    pointer-events: none;
  }

  .card:hover .quick,
  .quick:focus-within {
    opacity: 1;
    pointer-events: auto;
  }

  .quick :global(.icon-button) {
    width: 34px;
    height: 34px;
  }

  .compact .card {
    grid-template-columns: 30px minmax(0, 1fr);
    padding-top: 6px;
  }

  .compact .avatar {
    width: 30px;
    height: 30px;
    margin-top: 5px;
    font-size: 13px;
  }

  .compact .snippet {
    display: none;
  }

  .compact .star {
    bottom: -4px;
  }

  .swipe {
    position: absolute;
    inset: 1px 8px;
    display: flex;
    align-items: center;
    padding: 0 24px;
    border-radius: 16px;
    background: var(--surface-4);
    color: var(--text-2);
  }

  .swipe.left {
    justify-content: flex-end;
  }

  .swipe.ready {
    background: var(--primary);
    color: var(--on-primary);
  }
</style>
