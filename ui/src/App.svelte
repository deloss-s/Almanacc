<script lang="ts">
  import { onMount } from 'svelte'
  import * as api from './lib/api'
  import { formatDate, t } from './lib/i18n'
  import MessageView from './lib/MessageView.svelte'

  const PAGE = 50

  let info = $state<api.AppInfo>()
  let list = $state<api.MessageSummary[]>([])
  let runs = $state<api.SyncRun[]>([])
  let selected = $state<api.MessageSummary>()
  let query = $state('')
  let limit = $state(PAGE)
  let error = $state('')

  async function refresh() {
    const text = query
    const found = text.trim()
      ? await api.searchMessages(text, limit)
      : await api.messages(limit, 0)
    // A slower answer to an older query must not replace a newer one.
    if (text !== query) return
    list = found
    runs = await api.syncRuns(5)
  }

  async function run(action: () => Promise<unknown>) {
    error = ''
    try {
      await action()
    } catch (reason) {
      error = String(reason)
    }
  }

  const load = () =>
    run(async () => {
      info = await api.appInfo()
      await refresh()
    })

  const setDemo = (enabled: boolean) =>
    run(async () => {
      await api.setDemoMode(enabled)
      selected = undefined
      query = ''
      limit = PAGE
      await load()
    })

  const sync = () =>
    run(async () => {
      await api.syncNow()
      await refresh()
    })

  const search = () => {
    limit = PAGE
    return run(refresh)
  }

  const more = () => {
    limit += PAGE
    return run(refresh)
  }

  // Background sync may have added mail while the app was hidden.
  const onvisibilitychange = () => {
    if (!document.hidden) void run(refresh)
  }

  onMount(load)
</script>

<svelte:document {onvisibilitychange} />

{#if error}
  <p class="error" role="alert">{t('error.title', { reason: error })}</p>
{/if}

{#if info && !info.demoMode}
  <main class="welcome">
    <h1>{info.name}</h1>
    <h2>{t('welcome.title')}</h2>
    <p>{t('welcome.text')}</p>
    <button class="primary" onclick={() => setDemo(true)}>{t('welcome.demo')}</button>
  </main>
{:else if info}
  <div class={['shell', { reading: selected }]}>
    <header>
      <strong class="name">{info.name}</strong>
      <input
        type="search"
        placeholder={t('mail.search')}
        aria-label={t('mail.search')}
        bind:value={query}
        oninput={search}
      />
      <button class="primary" onclick={sync}>{t('mail.sync')}</button>
    </header>

    <section class="list" aria-label={t('mail.list')}>
      <ul>
        {#each list as message (message.id)}
          <li>
            <button
              class={['row', { unread: message.unread }]}
              aria-current={selected?.id === message.id}
              onclick={() => (selected = message)}
            >
              <span class="sender">
                {message.senderName}
                {#if message.unread}<span class="dot" role="img" aria-label={t('mail.unread')}
                  ></span>{/if}
              </span>
              <time>{formatDate(message.receivedAt)}</time>
              <span class="subject">{message.subject}</span>
              <span class="snippet">{message.snippet}</span>
            </button>
          </li>
        {:else}
          <li class="empty">{t('mail.empty')}</li>
        {/each}
      </ul>
      {#if list.length === limit}
        <button class="text" onclick={more}>{t('mail.more')}</button>
      {/if}
    </section>

    <main class="reading-pane">
      {#if selected}
        {#key selected.id}
          <MessageView message={selected} onback={() => (selected = undefined)} />
        {/key}
      {:else}
        <p class="empty">{t('message.select')}</p>
      {/if}
    </main>

    <footer>
      <span>{t('demo.badge')}</span>
      <button class="text" onclick={() => setDemo(false)}>{t('demo.leave')}</button>
      <details>
        <summary>{t('runs.title')}</summary>
        <ul>
          {#each runs as item (item.id)}
            <li>
              {formatDate(item.startedAt)} ·
              {t(item.trigger === 'background' ? 'runs.background' : 'runs.app')}
              {#if !item.uiStarted}({t('runs.noUi')}){/if} ·
              {item.error ?? t('runs.added', { count: item.newMessages })}
            </li>
          {/each}
        </ul>
      </details>
    </footer>
  </div>
{/if}

<style>
  .error {
    position: fixed;
    inset: auto 16px 16px;
    z-index: 1;
    margin: 0;
    padding: 12px 16px;
    border-radius: 16px;
    background: var(--surface-3);
    color: var(--danger);
    box-shadow: var(--shadow-1);
  }

  .welcome {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 8px;
    height: 100%;
    padding: 24px;
    text-align: center;
  }

  .welcome h1,
  .welcome h2,
  .welcome p {
    margin: 0;
    max-width: 44ch;
  }

  .welcome h2 {
    font-weight: 500;
  }

  .welcome .primary {
    margin-top: 16px;
  }

  button {
    border: 0;
    background: none;
    cursor: pointer;
  }

  .primary {
    padding: 0 20px;
    height: 44px;
    border-radius: 22px;
    background: var(--primary-container);
    color: var(--on-primary-container);
    font-weight: 500;
    white-space: nowrap;
  }

  .text {
    padding: 8px 12px;
    border-radius: 16px;
    color: var(--primary);
  }

  .text:hover {
    background: var(--hover);
  }

  .shell {
    display: grid;
    grid-template: auto minmax(0, 1fr) auto / minmax(280px, 380px) minmax(0, 1fr);
    gap: 12px;
    height: 100%;
    padding: max(12px, env(safe-area-inset-top)) 16px max(8px, env(safe-area-inset-bottom));
  }

  header,
  footer {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 12px;
  }

  footer {
    align-items: baseline;
    color: var(--text-2);
    font-size: 12px;
  }

  footer ul {
    margin: 4px 0;
    padding: 0;
    list-style: none;
  }

  .name {
    font-size: 20px;
    font-weight: 500;
  }

  input {
    flex: 1;
    min-width: 0;
    max-width: 720px;
    height: 48px;
    padding: 0 20px;
    border: 0;
    border-radius: 24px;
    background: var(--surface-3);
  }

  .list,
  .reading-pane {
    min-height: 0;
    overflow: auto;
    border-radius: 28px;
    background: var(--surface-1);
  }

  .list ul {
    margin: 0;
    padding: 8px;
    list-style: none;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 2px 8px;
    width: 100%;
    padding: 10px 14px;
    border-radius: 16px;
    text-align: start;
    transition: background 0.15s var(--ease);
  }

  .row:hover {
    background: var(--hover);
  }

  .row[aria-current='true'] {
    background: var(--selected);
    color: var(--selected-text);
  }

  .unread .sender,
  .unread .subject {
    font-weight: 650;
  }

  .subject,
  .snippet {
    grid-column: 1 / -1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .snippet,
  time,
  .empty {
    color: var(--text-2);
  }

  .row[aria-current='true'] :is(.snippet, time) {
    color: inherit;
  }

  .dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--primary);
  }

  .empty {
    padding: 24px;
    text-align: center;
  }

  @media (max-width: 720px) {
    .shell {
      grid-template-columns: minmax(0, 1fr);
    }

    .name,
    .shell:not(.reading) .reading-pane,
    .reading .list {
      display: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .row {
      transition: none;
    }
  }
</style>
