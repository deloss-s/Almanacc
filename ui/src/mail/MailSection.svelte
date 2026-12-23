<script lang="ts">
  import { app, hasDrawer, listWidth } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import Resizer from '../lib/Resizer.svelte'
  import SearchBar from '../shell/SearchBar.svelte'
  import SyncButton from '../shell/SyncButton.svelte'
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

  backCloses(
    () => mail.full && mail.open !== undefined,
    () => (mail.full = false),
  )
  $effect(() => {
    if (!mail.open) mail.full = false
  })

  const full = $derived(mail.full && mail.open !== undefined)
  /** Reading takes the whole width when the list and the message do not fit together. */
  const reading = $derived((app.medium || full) && mail.open !== undefined)
  /** On a touch screen the message uses the height beside the search field, too. */
  const tall = $derived(hasDrawer() && !app.medium)
</script>

{#snippet searchBar()}
  <div class="topbar">
    <SearchBar label={t('mail.search')} hint={t('mail.searchHint')} value={mail.query} oninput={search} />
    <SyncButton />
  </div>
{/snippet}

{#if !full}<MailPanel />{/if}
<main class={['section', { full }]}>
  {#if !tall && !(reading && (full || hasDrawer()))}{@render searchBar()}{/if}
  <div class="content">
    <!-- The list stays in the page while a message covers it, so that its position is kept. -->
    <div
      class={['list', { hidden: reading }]}
      style:width={listWidth()}
    >
      {#if tall}{@render searchBar()}{/if}
      <div class="messages"><MessageList /></div>
    </div>
    {#if !app.medium && !full}
      <Resizer label={t('panel.resize')} bind:value={app.prefs.listWidth} min={320} max={640} />
    {/if}
    {#if mail.open}
      <div class={['reading', { covers: app.medium }]}><ThreadView thread={mail.open} /></div>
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
  .full {
    padding-left: 10px;
  }

  .list {
    display: flex;
    flex: none;
    flex-direction: column;
    min-width: 0;
  }

  .messages {
    flex: 1;
    min-height: 0;
  }

  .hidden {
    display: none;
  }

  .reading {
    flex: 1;
    min-width: 0;
  }
</style>
