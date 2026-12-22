<script lang="ts">
  import * as api from './api'
  import { formatDate, t } from './i18n'

  let { message, onback }: { message: api.MessageSummary; onback: () => void } = $props()

  let showImages = $state(false)
  const frame = $derived(api.messageFrame(message.id, showImages))
</script>

<article>
  <header>
    <button class="back" onclick={onback}>{t('message.back')}</button>
    <h1>{message.subject}</h1>
    <p>
      <strong>{message.senderName}</strong>
      &lt;{message.senderAddress}&gt; · {formatDate(message.receivedAt)}
    </p>
  </header>
  {#await frame then { url, sandbox, blockedImages }}
    {#if blockedImages > 0}
      <p class="notice">
        {t('message.blocked', { count: blockedImages })}
        <button onclick={() => (showImages = true)}>{t('message.showImages')}</button>
      </p>
    {/if}
    <!-- No scripts, forms or same-origin access. See notes/html-mail.md. -->
    <iframe
      title={t('message.body')}
      src={url}
      {sandbox}
      referrerpolicy="no-referrer"
    ></iframe>
  {:catch reason}
    <p class="notice" role="alert">{t('error.title', { reason: String(reason) })}</p>
  {/await}
</article>

<style>
  article {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  header {
    padding: 16px 24px 8px;
  }

  h1 {
    margin: 0;
    font-size: 22px;
    font-weight: 500;
  }

  p {
    margin: 4px 0;
    color: var(--text-2);
    overflow-wrap: anywhere;
  }

  button {
    padding: 6px 12px;
    border: 0;
    border-radius: 16px;
    background: none;
    color: var(--primary);
    cursor: pointer;
  }

  button:hover {
    background: var(--hover);
  }

  .notice {
    margin: 4px 24px;
  }

  iframe {
    flex: 1;
    margin: 8px 16px 16px;
    border: 0;
    border-radius: 16px;
    background: #fff;
  }

  @media (min-width: 721px) {
    .back {
      display: none;
    }
  }
</style>
