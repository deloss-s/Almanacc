<script lang="ts">
  import { app } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import Resizer from '../lib/Resizer.svelte'
  import SearchBar from '../shell/SearchBar.svelte'
  import { compose, mail, search } from './mail.svelte'
  import MailPanel from './MailPanel.svelte'
  import MessageList from './MessageList.svelte'
  import ThreadView from './ThreadView.svelte'

  backCloses(
    () => mail.checked.length > 0,
    () => (mail.checked = []),
  )
  backCloses(
    () => mail.open !== undefined,
    () => (mail.open = undefined),
  )

  /** Reading takes the whole width when the list and the message do not fit together. */
  const reading = $derived(app.medium && mail.open !== undefined)
</script>

<MailPanel />
<main class="section">
  {#if !(app.narrow && reading)}
    <div class="topbar">
      <SearchBar label={t('mail.search')} hint={t('mail.searchHint')} value={mail.query} oninput={search} />
    </div>
  {/if}
  <div class="content">
    <!-- The list stays in the page while a message covers it, so that its position is kept. -->
    <div
      class={['list', { hidden: reading }]}
      style:width={app.medium ? '100%' : `${app.prefs.listWidth}px`}
    >
      <MessageList />
    </div>
    {#if !app.medium}
      <Resizer label={t('panel.resize')} bind:value={app.prefs.listWidth} min={320} max={640} />
    {/if}
    {#if mail.open}
      <div class="reading"><ThreadView thread={mail.open} /></div>
    {:else if !app.medium}
      <div class="surface reading"><p class="empty">{t('message.select')}</p></div>
    {/if}
  </div>
  {#if app.narrow && !mail.open && mail.checked.length === 0}
    <button type="button" class="new-button floating" onclick={compose}>
      <Icon name="edit" />
      {t('mail.compose')}
    </button>
  {/if}
</main>

<style>
  .list {
    flex: none;
    min-width: 0;
  }

  .hidden {
    display: none;
  }

  .reading {
    flex: 1;
    min-width: 0;
  }
</style>
