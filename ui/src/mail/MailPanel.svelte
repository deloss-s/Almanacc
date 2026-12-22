<script lang="ts">
  import type { Account } from '../lib/api'
  import { app, mailAccounts, hasDrawer } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { IconName } from '../lib/icons'
  import { t } from '../lib/i18n'
  import Menu, { type MenuItem, type MenuState } from '../lib/Menu.svelte'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import FolderDialog, { type FolderTask } from './FolderDialog.svelte'
  import { compose, folderMailbox, mail, PLACES, show, unread } from './mail.svelte'

  let menu = $state<MenuState>()
  let task = $state<FolderTask>()

  /** The menu of an account, or of one of its folders. */
  function openMenu(event: MouseEvent, account: Account, name = '') {
    event.preventDefault()
    const begin = (kind: FolderTask['kind']) => () => (task = { kind, account, name })
    const items: MenuItem[] = name
      ? [
          { icon: 'edit', label: t('folder.rename'), run: begin('rename') },
          { icon: 'add', label: t('folder.createInside'), run: begin('create') },
          { icon: 'trash', label: t('folder.delete'), run: begin('delete') },
        ]
      : [
          { icon: 'add', label: t('folder.create'), run: begin('create') },
          {
            icon: 'settings',
            label: t('account.settings'),
            run: () => (app.accountOpen = { account }),
          },
        ]
    menu = { x: event.clientX, y: event.clientY, items }
  }
</script>

{#snippet item(mailbox: string, account: Account, icon: IconName, label: string, folder = '')}
  {const accountId = $derived(account.id)}
  {const count = $derived(['trash', 'sent', 'drafts'].includes(mailbox) ? 0 : unread(mailbox, accountId))}
  <button
    type="button"
    class="nav-item"
    aria-current={mail.mailbox === mailbox && mail.accountId === accountId && !mail.query}
    onclick={() => show(mailbox, accountId)}
    oncontextmenu={(event) => openMenu(event, account, folder)}
  >
    <Icon name={icon} size={20} />
    <span class="label">{label}</span>
    {#if count > 0}<span class="count">{count}</span>{/if}
  </button>
{/snippet}

<SidePanel label={t('mail.places')}>
  {#if !hasDrawer()}
    <button type="button" class="new-button" onclick={compose}>
      <Icon name="edit" />
      {t('mail.compose')}
    </button>
  {/if}
  <nav aria-label={t('mail.places')}>
    {#each mailAccounts() as account (account.id)}
      <AccountGroup {account} bind:closed={app.prefs.closedInMail} oncontextmenu={(event) => openMenu(event, account)}>
        {#snippet end(open)}
          {const count = $derived(unread('inbox', account.id))}
          {#if !open && count > 0}<span class="count">{count}</span>{/if}
        {/snippet}
        <!-- The outbox is worth a place only while something waits there. -->
        {#each PLACES.filter((place) => place.id !== 'outbox' || unread('outbox', account.id) > 0) as place (place.id)}
          {@render item(place.id, account, place.icon, t(place.label))}
        {/each}
        {#each mail.folders.filter((folder) => folder.accountId === account.id) as folder (folder.name)}
          {@render item(folderMailbox(folder), account, 'folder', folder.name, folder.name)}
        {/each}
      </AccountGroup>
    {/each}
  </nav>
</SidePanel>

{#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}
{#if task}<FolderDialog {task} onclose={() => (task = undefined)} />{/if}

<style>
  nav {
    margin-top: 12px;
  }

  .count {
    font-weight: 600;
    font-size: 12px;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    nav {
      margin-top: 0;
    }

    .nav-item {
      height: 48px;
      border-radius: 24px;
    }
  }
</style>
