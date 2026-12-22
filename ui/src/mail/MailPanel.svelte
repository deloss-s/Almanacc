<script lang="ts">
  import { app, mailAccounts } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { IconName } from '../lib/icons'
  import { t } from '../lib/i18n'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import { compose, folderMailbox, mail, PLACES, show, unread } from './mail.svelte'
</script>

{#snippet item(mailbox: string, accountId: number, icon: IconName, label: string)}
  {const count = $derived(['trash', 'sent', 'drafts'].includes(mailbox) ? 0 : unread(mailbox, accountId))}
  <button
    type="button"
    class="nav-item"
    aria-current={mail.mailbox === mailbox && mail.accountId === accountId && !mail.query}
    onclick={() => show(mailbox, accountId)}
  >
    <Icon name={icon} size={20} />
    <span class="label">{label}</span>
    {#if count > 0}<span class="count">{count}</span>{/if}
  </button>
{/snippet}

<SidePanel label={t('mail.places')}>
  {#if !app.narrow}
    <button type="button" class="new-button" onclick={compose}>
      <Icon name="edit" />
      {t('mail.compose')}
    </button>
  {/if}
  <nav aria-label={t('mail.places')}>
    {#each mailAccounts() as account (account.id)}
      <AccountGroup {account} bind:closed={app.prefs.closedInMail}>
        {#snippet end(open)}
          {const count = $derived(unread('inbox', account.id))}
          {#if !open && count > 0}<span class="count">{count}</span>{/if}
        {/snippet}
        <!-- The outbox is worth a place only while something waits there. -->
        {#each PLACES.filter((place) => place.id !== 'outbox' || unread('outbox', account.id) > 0) as place (place.id)}
          {@render item(place.id, account.id, place.icon, t(place.label))}
        {/each}
        {#each mail.folders.filter((folder) => folder.accountId === account.id) as folder (folder.name)}
          {@render item(folderMailbox(folder), account.id, 'folder', folder.name)}
        {/each}
      </AccountGroup>
    {/each}
  </nav>
</SidePanel>

<style>
  nav {
    margin-top: 12px;
  }

  .count {
    font-weight: 600;
    font-size: 12px;
  }

  @media (max-width: 720px) {
    nav {
      margin-top: 0;
    }

    .nav-item {
      height: 48px;
      border-radius: 24px;
    }
  }
</style>
