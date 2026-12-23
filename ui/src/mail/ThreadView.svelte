<script lang="ts">
  import { onMount } from 'svelte'
  import * as api from '../lib/api'
  import { account, app, attempt, hasDrawer, showSnackbar } from '../lib/app.svelte'
  import { fromSeconds } from '../lib/dates'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { formatDate, formats, formatSize, t } from '../lib/i18n'
  import Menu, { type MenuState } from '../lib/Menu.svelte'
  import { pinch } from '../lib/layers.svelte'
  import { moveTargets, threadActions } from './actions'
  import { answer, fullDate, mail } from './mail.svelte'
  import { answerTo } from './people'

  let { thread }: { thread: api.Conversation } = $props()

  let messages = $state<api.Message[]>([])
  /** The message with remote images allowed. */
  let imagesFor = $state<number>()
  let menu = $state<MenuState>()

  /** The thread that `messages` belong to. */
  let shown = ''

  /** A tablet has room for the answers beside the other actions, and little height. */
  const compact = $derived(hasDrawer() && !app.narrow)

  const threadKey = $derived(`${thread.accountId}/${thread.threadId}`)

  $effect(() => {
    void [threadKey, app.revision, thread.messageCount]
    let current = true
    void attempt(async () => {
      const mailbox = mail.query.trim() ? 'inbox' : mail.mailbox
      const found = await api.thread(thread, mailbox)
      if (!current) return
      const isNew = shown !== threadKey || found.length > messages.length
      shown = threadKey
      messages = found
      // A background refresh keeps the message that the user is reading, or all of them closed.
      const same = found.find((message) => message.id === mail.message?.id)
      if (isNew) mail.message = found.at(-1)
      else if (mail.message) mail.message = same ?? found.at(-1)
    })
    return () => (current = false)
  })

  const opened = $derived(mail.message)
  // A refresh makes new objects. Only another message may load the frame again.
  const openedId = $derived(opened?.id)
  let width = $state(0)
  /** With fingers a message fits the screen and can be enlarged. A mouse can scroll sideways. */
  const fitted = $derived(hasDrawer() ? width : undefined)
  const frame = $derived(
    openedId === undefined || fitted === 0
      ? undefined
      : api.messageFrame(openedId, imagesFor === openedId, fitted),
  )
  $effect(() => {
    void [openedId, fitted]
    pinch.scale = 1
  })
  onMount(() => {
    window.almanaccAndroid?.setReading(true)
    return () => window.almanaccAndroid?.setReading(false)
  })
  /** What the buttons below answer. */
  const answered = $derived(opened ?? messages.at(-1))
  const canAnswerAll = $derived(
    answered && answerTo(answered, 'replyAll', account(answered.accountId)?.address ?? '').cc,
  )
  const files = $derived(
    (opened?.attachments ?? [])
      .map((file, index) => ({ file, index }))
      // Images inside the text are shown there.
      .filter(({ file }) => !file.content_id),
  )
  /** Attachments that are being downloaded. */
  let busy = $state<string[]>([])

  async function withFile(message: api.Message, index: number, action: () => Promise<unknown>) {
    const id = `${message.id}/${index}`
    if (busy.includes(id)) return
    busy.push(id)
    await attempt(action)
    busy = busy.filter((item) => item !== id)
  }

  const save = (message: api.Message, index: number) =>
    withFile(message, index, async () => {
      const path = await api.saveAttachment(message.id, index)
      showSnackbar({ text: t('message.saved', { path }) })
    })

  const alwaysShow = (message: api.Message) =>
    attempt(async () => {
      await api.trustImages(message.senderAddress)
      imagesFor = message.id
    })
</script>

<article class={['surface', { touch: hasDrawer(), compact }]}>
  <div class="toolbar">
    {#if app.medium && !(mail.full && !app.narrow)}
      <IconButton icon="back" label={t('message.back')} onclick={() => (mail.open = undefined)} />
    {/if}
    {#each threadActions([thread]) as item (item.id)}
      <IconButton
        icon={item.icon}
        label={item.label}
        accent={item.id === 'star' && thread.starred}
        onclick={item.run}
      />
    {/each}
    <IconButton
      icon="move"
      label={t('action.move')}
      onclick={(event) =>
        (menu = { x: event.clientX, y: event.clientY, items: moveTargets([thread]) })}
    />
    <span class="space"></span>
    {#if compact && answered}
      <IconButton icon="reply" label={t('action.reply')} onclick={() => answer(answered, 'reply')} />
      {#if canAnswerAll}
        <IconButton
          icon="replyAll"
          label={t('action.replyAll')}
          onclick={() => answer(answered, 'replyAll')}
        />
      {/if}
      <IconButton
        icon="forward"
        label={t('action.forward')}
        onclick={() => answer(answered, 'forward')}
      />
    {/if}
    {#if !app.narrow}
      <IconButton
        icon={mail.full ? 'collapse' : 'expand'}
        label={t(mail.full ? 'message.shrink' : 'message.expand')}
        onclick={() => (mail.full = !mail.full)}
      />
    {/if}
  </div>
  <h1>{thread.subject || t('mail.noSubject')}</h1>
  <div class="messages">
    {#each messages as message (message.id)}
      {const isOpen = $derived(opened?.id === message.id)}
      <section class={{ open: isOpen }}>
        <button
          type="button"
          class="head"
          aria-expanded={isOpen}
          title={isOpen ? t('message.collapse') : undefined}
          onclick={() => (mail.message = isOpen ? undefined : message)}
        >
          <span class="avatar" style:--account={account(message.accountId)?.color}>
            {(message.senderName || message.senderAddress).charAt(0).toUpperCase()}
          </span>
          <span class="who">
            <span class="sender">
              <strong>{message.senderName || message.senderAddress}</strong>
              {#if isOpen && message.senderName && message.senderName !== message.senderAddress}<span class="address">{message.senderAddress}</span>{/if}
            </span>
            <span class="second">
              {isOpen ? t('mail.to', { name: message.recipients }) : message.snippet}
              {#if isOpen && message.cc}· {t('message.cc', { name: message.cc })}{/if}
            </span>
          </span>
          <time title={fullDate(message)}>
            {(isOpen && !app.narrow ? formats.full : formatDate)(fromSeconds(message.receivedAt))}
          </time>
          <span class="arrow"><Icon name="down" size={20} /></span>
        </button>
        {#if isOpen}
          <div class="measure" bind:clientWidth={width}></div>
          {#await frame then content}
            {#if content}
              {#if content.blockedImages > 0}
                <p class="notice">
                  <Icon name="image" size={18} />
                  <span>{t('message.blocked', { count: content.blockedImages })}</span>
                  <button
                    type="button"
                    class="button text"
                    onclick={() => (imagesFor = message.id)}>{t('message.showImages')}</button
                  >
                  <button type="button" class="button text" onclick={() => alwaysShow(message)}
                    >{t('message.alwaysShow')}</button
                  >
                </p>
              {/if}
              <!-- No scripts, forms or same-origin access. See notes/html-mail.md. -->
              <iframe
                style:zoom={hasDrawer() ? pinch.scale : undefined}
                title={t('message.body')}
                src={content.url}
                sandbox={content.sandbox}
                referrerpolicy="no-referrer"
              ></iframe>
            {/if}
          {:catch reason}
            <p class="notice" role="alert">{t('error.title', { reason: String(reason) })}</p>
          {/await}
          {#if files.length > 0}
            <ul class="attachments" aria-label={t('mail.attachments')}>
              {#each files as { file, index } (index)}
                <li class={{ busy: busy.includes(`${message.id}/${index}`) }}>
                  <button
                    type="button"
                    class="file"
                    title={t('message.open', { name: file.name })}
                    onclick={() =>
                      withFile(message, index, () => api.openAttachment(message.id, index))}
                  >
                    <Icon name="attach" size={18} />
                    <span>{file.name}</span>
                    <small>{formatSize(file.size)}</small>
                  </button>
                  <IconButton
                    icon="download"
                    label={t('message.save', { name: file.name })}
                    onclick={() => save(message, index)}
                  />
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      </section>
    {/each}
  </div>
  {#if answered && !compact}
    <div class="answer">
      <button type="button" class="button tonal" onclick={() => answer(answered, 'reply')}>
        <Icon name="reply" size={20} />{t('action.reply')}
      </button>
      {#if canAnswerAll}
        <button type="button" class="button tonal" onclick={() => answer(answered, 'replyAll')}>
          <Icon name="replyAll" size={20} />{t('action.replyAll')}
        </button>
      {/if}
      <button type="button" class="button tonal" onclick={() => answer(answered, 'forward')}>
        <Icon name="forward" size={20} />{t('action.forward')}
      </button>
    </div>
  {/if}
</article>

{#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}

<style>
  article {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .toolbar {
    display: flex;
    align-items: center;
    height: 60px;
    padding: 0 14px;
  }

  h1 {
    padding: 4px 28px 12px;
    font-size: 24px;
    line-height: 1.25;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  .messages {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
    padding: 2px 16px;
    overflow-y: auto;
  }

  section {
    flex: none;
    overflow: hidden;
    border: 1px solid var(--outline-variant);
    border-radius: 18px;
    background: var(--surface-2);
  }

  section.open {
    display: flex;
    flex: 1 0 300px;
    flex-direction: column;
    padding: 0 8px 8px;
    border-color: var(--outline);
    background: var(--surface-1);
  }

  section.open .head {
    padding-inline: 4px;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 10px 12px;
    border-radius: 16px;
    text-align: start;
  }

  section:not(.open) .head:hover {
    background: var(--surface-3);
  }

  .arrow {
    display: grid;
    flex: none;
    color: var(--text-2);
    transition: transform 0.15s var(--ease);
  }

  .open .arrow {
    transform: rotate(180deg);
  }

  /* A closed message says a little more, so that the thread can be skimmed. */
  section:not(.open) .second {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    white-space: normal;
  }

  .avatar {
    display: grid;
    flex: none;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--account) 20%, var(--surface-1));
    color: color-mix(in srgb, var(--account) 60%, var(--text));
    font-weight: 600;
    font-size: 16px;
  }

  .who {
    display: grid;
    flex: 1;
    min-width: 0;
  }

  .sender,
  .second {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  strong {
    font-weight: 600;
  }

  .address,
  .second,
  time {
    color: var(--text-2);
    font-size: 13px;
  }

  .address {
    padding-left: 6px;
  }

  time {
    flex: none;
  }

  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 6px 0;
    padding: 4px 6px 4px 16px;
    border-radius: 16px;
    background: var(--surface-3);
    color: var(--text-2);
  }

  .notice span {
    flex: 1;
  }

  iframe {
    flex: 1;
    width: 100%;
    min-height: 0;
    margin-top: 6px;
    border: 0;
    border-radius: 16px;
    background: #fff;
  }

  .attachments {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 12px;
  }

  .attachments li {
    display: flex;
    align-items: center;
    max-width: 100%;
    border-radius: 12px;
    background: var(--surface-3);
  }

  .attachments .busy {
    opacity: 0.5;
  }

  .file {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 40px;
    padding-left: 12px;
  }

  .attachments span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .attachments small {
    flex: none;
    color: var(--text-2);
  }

  .answer {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 14px 20px 20px;
  }

  .tonal {
    padding: 0 20px 0 14px;
    background: var(--surface-3);
  }

  .tonal:hover {
    background: var(--surface-4);
  }

  /* Fingers: the message takes the whole width, without frames around it. */
  .touch .messages {
    gap: 0;
    padding: 0;
  }

  .touch section,
  .touch section.open {
    padding: 0;
    border-width: 0 0 1px;
    border-color: var(--outline-variant);
    border-radius: 0;
    background: none;
  }

  .touch section.open:last-child {
    border-bottom: 0;
  }

  .touch section.open .head {
    padding-inline: 16px;
  }

  .touch .notice {
    flex-wrap: wrap;
    margin: 4px 12px;
  }

  .touch .notice span {
    flex-basis: 60%;
  }

  .touch iframe {
    margin-top: 0;
    border-radius: 0;
  }

  .touch .attachments {
    padding: 12px 12px 4px;
  }

  .compact .toolbar {
    height: 52px;
    padding: 0 6px;
  }

  .compact h1 {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    flex: none;
    overflow: hidden;
    margin: 0 20px 4px;
    padding: 0;
    font-size: 19px;
  }

  .compact .head {
    padding-block: 6px;
  }

  .space {
    flex: 1;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .toolbar {
      padding: 0 4px;
    }

    h1 {
      padding: 0 20px 8px;
      font-size: 21px;
    }

    .answer {
      padding: 12px 12px calc(12px + var(--inset-bottom));
    }

    .tonal {
      flex: 1;
    }
  }
</style>
