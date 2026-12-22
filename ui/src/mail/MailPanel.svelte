<script lang="ts">
  import { app } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { IconName } from '../lib/icons'
  import { t } from '../lib/i18n'
  import SidePanel from '../shell/SidePanel.svelte'
  import { compose, folderMailbox, mail, PLACES, show, unread } from './mail.svelte'
</script>

{#snippet item(mailbox: string, accountId: number | null, icon: IconName, label: string)}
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
    {#each PLACES as place (place.id)}
      {@render item(place.id, null, place.icon, t(place.label))}
    {/each}
    {#each app.accounts as account (account.id)}
      <h2 class="panel-title" title={account.address}>
        <span class="dot" style:background={account.color}></span>
        {account.name}
      </h2>
      {@render item('inbox', account.id, 'inbox', t('mail.inbox'))}
      {#each mail.folders.filter((folder) => folder.accountId === account.id) as folder (folder.name)}
        {@render item(folderMailbox(folder), account.id, 'folder', folder.name)}
      {/each}
    {/each}
  </nav>
</SidePanel>

<style>
  nav {
    margin-top: 16px;
  }

  h2 {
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
