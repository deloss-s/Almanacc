<script lang="ts">
  import { app, mailAccounts, problemText } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { IconName } from '../lib/icons'
  import { t } from '../lib/i18n'
  import SidePanel from '../shell/SidePanel.svelte'
  import { compose, folderMailbox, mail, PLACES, show, unread } from './mail.svelte'

  /** Messages that wait to be sent. */
  const waiting = $derived(unread('outbox'))
  /** Two accounts can have the same name. */
  const title = (account: (typeof app.accounts)[number]) =>
    app.accounts.some((other) => other.id !== account.id && other.name === account.name)
      ? account.address
      : account.name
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
    {#each PLACES.filter((place) => place.id !== 'outbox' || waiting > 0) as place (place.id)}
      {@render item(place.id, null, place.icon, t(place.label))}
    {/each}
    {#each mailAccounts() as account (account.id)}
      <h2 class="panel-title" title={account.address}>
        <span class="dot" style:background={account.color}></span>
        <span class="name">{title(account)}</span>
      </h2>
      {#if account.problem}
        <button type="button" class="problem" onclick={() => (app.accountOpen = { account })}>
          <Icon name="warning" size={16} />{problemText(account.problem, account.kind)}
        </button>
      {/if}
      {@render item('inbox', account.id, 'inbox', t('mail.inbox'))}
      {#each mail.folders.filter((folder) => folder.accountId === account.id) as folder (folder.name)}
        {@render item(folderMailbox(folder), account.id, 'folder', folder.name)}
      {/each}
    {/each}
  </nav>
</SidePanel>

<style>
  nav {
    margin-top: 12px;
  }

  h2 {
    margin-top: 8px;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .problem {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 16px 6px;
    color: var(--danger);
    font-size: 12px;
    text-align: start;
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
