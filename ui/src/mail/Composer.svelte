<script lang="ts">
  import { onDestroy, onMount } from 'svelte'
  import * as api from '../lib/api'
  import { app, attempt } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import type { IconName } from '../lib/icons'
  import { formatSize, t, type MessageKey } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import AddressField from './AddressField.svelte'
  import { discard, mail, persist, refresh, send } from './mail.svelte'

  let { draft }: { draft: api.Draft } = $props()

  // svelte-ignore state_referenced_locally
  let copies = $state(Boolean(draft.cc || draft.bcc))
  let showQuote = $state(false)
  let dragging = $state(false)
  let editor = $state<HTMLDivElement>()
  let form = $state<HTMLFormElement>()
  let files = $state<HTMLInputElement>()
  let saved = content()

  const quote = $derived(
    showQuote && draft.quotedId !== null ? api.messageFrame(draft.quotedId, false) : undefined,
  )
  const tools: { command: string; icon: IconName; label: MessageKey }[] = [
    { command: 'bold', icon: 'bold', label: 'composer.bold' },
    { command: 'italic', icon: 'italic', label: 'composer.italic' },
    { command: 'underline', icon: 'underline', label: 'composer.underline' },
    { command: 'insertUnorderedList', icon: 'list', label: 'composer.list' },
  ]

  /** What the user can change, to see whether there is anything to save. */
  function content() {
    return JSON.stringify({ ...draft, id: 0 })
  }

  onMount(() => {
    if (!editor) return
    // The HTML is either made in this app with escaped text or cleaned by the core.
    // eslint-disable-next-line svelte/no-dom-manipulating -- Svelte renders nothing inside it
    editor.innerHTML = draft.html
    const field = draft.to ? editor : form?.querySelector('input')
    field?.focus()
  })

  // Another message may replace this one before the timer saves it.
  // svelte-ignore state_referenced_locally
  const own = draft
  onDestroy(() => {
    if (mail.composer && JSON.stringify({ ...own, id: 0 }) !== saved) void persist(own)
  })

  $effect(() => {
    if (content() === saved) return
    const timer = setTimeout(save, 800)
    return () => clearTimeout(timer)
  })

  async function save() {
    const now = content()
    if (now === saved) return
    if (await persist(draft)) saved = now
  }

  async function close() {
    // The property is gone as soon as the composer closes.
    const closed = draft
    const changed = content() !== saved
    mail.composer = undefined
    if (changed) await persist(closed)
    await attempt(refresh)
  }

  backCloses(
    () => true,
    () => void close(),
  )

  function attach(list: FileList | undefined | null) {
    for (const file of list ?? []) draft.attachments.push({ name: file.name, size: file.size })
  }

  function onkeydown(event: KeyboardEvent) {
    event.stopPropagation()
    if (event.key === 'Escape') void close()
    if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) void submit()
  }

  async function submit() {
    if (draft.to.trim()) await send(draft)
    else form?.querySelector('input')?.focus()
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form
  bind:this={form}
  class={{ dragging }}
  aria-label={t('composer.title')}
  {onkeydown}
  onsubmit={(event) => {
    event.preventDefault()
    void submit()
  }}
  ondragover={(event) => {
    event.preventDefault()
    dragging = true
  }}
  ondragleave={() => (dragging = false)}
  ondrop={(event) => {
    event.preventDefault()
    dragging = false
    attach(event.dataTransfer?.files)
  }}
>
  <header>
    <h2>{t('composer.title')}</h2>
    <IconButton icon="trash" label={t('composer.discard')} onclick={() => discard(draft)} />
    <IconButton icon="close" label={t('composer.close')} onclick={close} />
  </header>
  <div class="fields">
    <label class="line">
      <span>{t('composer.from')}</span>
      <select bind:value={draft.accountId}>
        {#each app.accounts as account (account.id)}
          <option value={account.id}>{account.name} · {account.address}</option>
        {/each}
      </select>
    </label>
    <div class="line">
      <AddressField label={t('composer.to')} bind:value={draft.to} />
      {#if !copies}
        <button type="button" class="button text" onclick={() => (copies = true)}>
          {t('composer.copies')}
        </button>
      {/if}
    </div>
    {#if copies}
      <div class="line"><AddressField label={t('composer.cc')} bind:value={draft.cc} /></div>
      <div class="line"><AddressField label={t('composer.bcc')} bind:value={draft.bcc} /></div>
    {/if}
    <label class="line">
      <span>{t('composer.subject')}</span>
      <input type="text" bind:value={draft.subject} />
    </label>
  </div>
  <div class="body">
    <div
      bind:this={editor}
      class="editor"
      contenteditable="true"
      role="textbox"
      tabindex="0"
      aria-multiline="true"
      aria-label={t('message.body')}
      oninput={(event) => (draft.html = event.currentTarget.innerHTML)}
      onpaste={(event) => {
        if (!event.clipboardData?.files.length) return
        event.preventDefault()
        attach(event.clipboardData.files)
      }}
    ></div>
    {#if draft.quotedId !== null}
      <button
        type="button"
        class="quote"
        aria-expanded={showQuote}
        title={t('composer.quote')}
        aria-label={t('composer.quote')}
        onclick={() => (showQuote = !showQuote)}
      >
        <Icon name="quote" size={18} />
      </button>
      {#await quote then content}
        {#if content}
          <iframe
            title={t('composer.quote')}
            src={content.url}
            sandbox={content.sandbox}
            referrerpolicy="no-referrer"
          ></iframe>
        {/if}
      {/await}
    {/if}
  </div>
  {#if draft.attachments.length > 0}
    <ul aria-label={t('mail.attachments')}>
      {#each draft.attachments as file, index (index)}
        <li>
          <span>{file.name}</span>
          <small>{formatSize(file.size)}</small>
          <button
            type="button"
            aria-label={t('composer.detach', { name: file.name })}
            onclick={() => draft.attachments.splice(index, 1)}><Icon name="close" size={16} /></button
          >
        </li>
      {/each}
    </ul>
  {/if}
  <footer>
    <button type="submit" class="button filled"><Icon name="send" size={18} />{t('composer.send')}</button>
    <span class="space"></span>
    {#each tools as tool (tool.command)}
      <!-- Keep the selection in the text while a tool is pressed. -->
      <span role="presentation" onpointerdown={(event) => event.preventDefault()}>
        <IconButton
          icon={tool.icon}
          label={t(tool.label)}
          onclick={() => {
            editor?.focus()
            document.execCommand(tool.command)
          }}
        />
      </span>
    {/each}
    <IconButton icon="attach" label={t('composer.attach')} onclick={() => files?.click()} />
    <input
      bind:this={files}
      type="file"
      multiple
      hidden
      onchange={(event) => {
        attach(event.currentTarget.files)
        event.currentTarget.value = ''
      }}
    />
  </footer>
</form>

<style>
  form {
    position: fixed;
    right: 24px;
    bottom: 24px;
    z-index: 30;
    display: flex;
    flex-direction: column;
    width: min(620px, calc(100% - 48px));
    height: min(640px, calc(100% - 48px));
    overflow: hidden;
    border-radius: 28px;
    background: var(--surface-raised);
    box-shadow: var(--shadow-3);
    animation: rise 0.2s var(--ease);
  }

  form.dragging {
    outline: 3px dashed var(--primary);
    outline-offset: -8px;
  }

  header {
    display: flex;
    align-items: center;
    padding: 14px 12px 4px 24px;
  }

  h2 {
    flex: 1;
    font-weight: 500;
    font-size: 18px;
  }

  .fields {
    padding: 0 24px;
  }

  .line {
    display: flex;
    align-items: center;
    min-height: 45px;
    border-bottom: 1px solid var(--outline-variant);
  }

  .line > span {
    flex: none;
    width: 64px;
    color: var(--text-2);
  }

  .line > :is(input, select) {
    flex: 1;
    min-width: 0;
    height: 44px;
    border: 0;
    outline: 0;
    background: none;
  }

  .line:focus-within {
    border-color: var(--primary);
  }

  select option {
    background: var(--surface-raised);
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 90px;
    padding: 16px 24px 8px;
    overflow-y: auto;
  }

  .editor {
    flex: 1 0 auto;
    outline: 0;
    font-size: 15px;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }

  .editor :global(ul) {
    padding-left: 24px;
    list-style: disc;
  }

  .quote {
    display: grid;
    flex: none;
    place-items: center;
    width: 36px;
    height: 20px;
    margin: 8px 0;
    border-radius: 10px;
    background: var(--surface-4);
  }

  iframe {
    flex: none;
    height: 220px;
    border: 0;
    border-radius: 12px;
    background: #fff;
  }

  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    max-height: 96px;
    padding: 4px 24px;
    overflow-y: auto;
  }

  li {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 6px 0 14px;
    border-radius: 12px;
    background: var(--surface-4);
  }

  li button {
    display: grid;
    padding: 6px;
  }

  small {
    color: var(--text-2);
  }

  footer {
    display: flex;
    align-items: center;
    padding: 10px 16px 18px 20px;
  }

  .space {
    flex: 1;
  }

  @media (max-width: 720px) {
    form {
      inset: 0;
      width: 100%;
      height: 100%;
      padding: var(--inset-top) 0 var(--inset-bottom);
      border-radius: 0;
      background: var(--surface-1);
    }

    .line > :is(input, select),
    .editor {
      font-size: 16px;
    }

    .fields,
    .body {
      padding-inline: 20px;
    }
  }
</style>
