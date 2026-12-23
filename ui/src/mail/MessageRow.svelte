<script lang="ts">
  import type { Conversation } from '../lib/api'
  import { account, app, hasDrawer } from '../lib/app.svelte'
  import { fromSeconds } from '../lib/dates'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { formatDate, formats, t } from '../lib/i18n'
  import { glide } from '../lib/motion'
  import { swipeAction, threadActions, type Swipe } from './actions'
  import { key, mail, open, toggleStar } from './mail.svelte'
  import { sideways } from './swipe'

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

  /** Where the finger has moved the message to. It is no state: the page has nothing else to do. */
  let offset = 0
  let ready = $state(false)
  let moving = $state(false)
  let left = $state(false)
  let row = $state<HTMLElement>()
  let card = $state<HTMLElement>()
  /** What the swipe does. It stays until the message is back in its place. */
  let action = $state.raw<Swipe>()
  /** What the two directions do, worked out once for each finger. */
  let choices: { right?: Swipe | undefined; left?: Swipe | undefined } | undefined

  function swipeOf(x: number) {
    choices ??= {
      right: swipeAction(app.prefs.swipeRight, thread),
      left: swipeAction(app.prefs.swipeLeft, thread),
    }
    return x > 0 ? choices.right : choices.left
  }

  const swipe = sideways({
    enabled: () => hasDrawer() && !outgoing && mail.checked.length === 0,
    allowed: (x) => swipeOf(x) !== undefined,
    move(x, isReady) {
      if (!moving) for (const animation of card?.getAnimations() ?? []) animation.cancel()
      moving = true
      action = swipeOf(x)
      left = x < 0
      if (isReady && !ready) navigator.vibrate?.(12)
      ready = isReady
      offset = x
      if (card) card.style.transform = `translate3d(${x}px, 0, 0)`
    },
    end: (acts, speed) => void finish(acts, speed),
  })

  async function finish(acts: boolean, speed: number) {
    moving = false
    choices = undefined
    const { run, leaves } = action ?? {}
    if (acts && run && row && card) {
      ready = true
      const place = row.getBoundingClientRect()
      if (leaves) {
        const end = Math.sign(offset) * row.clientWidth
        if (!(await glide(card, offset, end, speed))) return
        offset = end
      }
      await run(place)
    }
    // Back to its place, unless the message has left the list.
    if (!card?.isConnected) return
    const from = offset
    offset = 0
    if (!(await glide(card, from, 0, acts ? 0 : speed))) return
    if (!moving) {
      action = undefined
      ready = false
    }
  }
</script>

<div
  class={['row', app.prefs.density, { unread: thread.unread, checked, moving }]}
  role="group"
  aria-label={thread.subject}
  {oncontextmenu}
  {@attach swipe}
  bind:this={row}
>
  {#if action}
    <div class={['swipe', action.id, { left, ready }]}>
      <Icon name={action.icon} />
      <span>{action.label}</span>
    </div>
  {/if}
  <div
    class="card"
    data-current={mail.open && key(mail.open) === key(thread)}
    bind:this={card}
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
        {#if thread.unread}<span class="dot" role="img" aria-label={t('mail.unread')}></span>{/if}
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
    padding: 2px 8px;
    overflow: hidden;
    /* Sideways is for swipe.ts, so the browser moves only up and down. */
    touch-action: pan-y;
  }

  .card {
    position: relative;
    display: grid;
    grid-template-columns: 40px minmax(0, 1fr);
    gap: 12px;
    height: 100%;
    padding: 10px 12px 0;
    border-radius: 16px;
    --card: var(--surface-1);
    background: var(--card);
    box-shadow: inset 0 0 0 1px var(--edge, color-mix(in srgb, var(--outline) 55%, transparent));
  }

  /* A layer of its own, so that the finger does not draw the text again and again. */
  .row:has(.swipe) .card {
    will-change: transform;
  }

  .unread .card {
    --edge: color-mix(in srgb, var(--primary) 32%, transparent);
    --card: color-mix(in srgb, var(--primary) 14%, var(--surface-1));
  }

  .card:hover {
    background: linear-gradient(var(--hover), var(--hover)), var(--card);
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

  .dot {
    flex: none;
    width: 10px;
    height: 10px;
    margin-left: auto;
    border-radius: 50%;
    background: var(--primary);
  }

  .dot + time {
    margin-left: 0;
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

  .row:not(.unread) .card:not([data-current='true']) :is(.name, .subject) {
    color: var(--text-2);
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
    /* A little smaller than the message, or its edge shines through where pixels are rounded. */
    inset: 3px 9px;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 23px;
    border-radius: 15px;
    background: var(--surface-4);
    color: var(--text-2);
    font-weight: 500;
    transition:
      background-color 0.18s,
      color 0.18s;
  }

  .swipe :global(svg) {
    transition: transform 0.25s cubic-bezier(0.3, 1.6, 0.5, 1);
  }

  .swipe.ready :global(svg) {
    transform: scale(1.25);
  }

  .swipe.left {
    flex-direction: row-reverse;
  }

  .swipe.ready {
    background: var(--primary);
    color: var(--on-primary);
  }

  .swipe.ready:is(.trash, .spam) {
    background: var(--danger);
    color: var(--surface-1);
  }
</style>
