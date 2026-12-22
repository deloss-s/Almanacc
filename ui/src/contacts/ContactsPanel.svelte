<script lang="ts">
  import * as api from '../lib/api'
  import { lacks } from '../lib/accounts'
  import { accountTitle, app, attempt, hasDrawer } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import Menu, { type MenuItem, type MenuState } from '../lib/Menu.svelte'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import CollectionDialog, { type CollectionTask } from '../shell/CollectionDialog.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import {
    contacts,
    editContact,
    exportContacts,
    importContacts,
    newContact,
    refreshContacts,
  } from './contacts.svelte'

  let menu = $state<MenuState>()
  let task = $state<CollectionTask>()

  const toggle = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setContactListVisible(id, visible)
      await refreshContacts()
    })

  const listsOf = (account: api.Account) =>
    contacts.lists.filter((list) => list.accountId === account.id)

  function openMenu(event: MouseEvent, account: api.Account, item?: api.ContactList) {
    event.preventDefault()
    const start = (kind: CollectionTask['kind'], list?: api.ContactList) => () =>
      (task = { kind, account, of: 'contactList', item: list })
    const items: MenuItem[] = []
    if (item && !item.isMain && !item.readOnly)
      items.push({ icon: 'edit', label: t('contactList.edit'), run: start('edit', item) })
    if (account.contacts === true)
      items.push({ icon: 'add', label: t('contactList.create'), run: start('create') })
    const { clientX: x, clientY: y } = event
    // Without a label, contacts of an account go to its main list. Address books have none.
    const own = (item ? [item] : listsOf(account)).filter((list) => !list.readOnly)
    const main = own.find((list) => list.isMain)
    const targets = main ? [main] : own
    const [first] = targets
    if (first)
      items.push({
        icon: 'upload',
        label: t('contacts.import'),
        run: () => {
          if (targets.length === 1) return importContacts(first)
          menu = {
            x,
            y,
            items: targets.map((list) => ({
              icon: 'contacts',
              label: t('contacts.importTo', { name: list.name }),
              run: () => importContacts(list),
            })),
          }
        },
      })
    if (item || listsOf(account).length > 0)
      items.push({
        icon: 'download',
        label: t(item ? 'contacts.export' : 'contacts.exportAll'),
        run: () => exportContacts(account.id, item, item?.name ?? accountTitle(account)),
      })
    if (!item)
      items.push({
        icon: 'settings',
        label: t('account.settings'),
        run: () => (app.accountOpen = { account }),
      })
    else if (!item.isMain && !item.readOnly)
      items.push({ icon: 'trash', label: t('contactList.delete'), run: start('delete', item) })
    menu = { x: event.clientX, y: event.clientY, items }
  }
</script>

<SidePanel label={t('contacts.lists')}>
  {#if !hasDrawer()}
    <button type="button" class="new-button" onclick={() => editContact(newContact())}>
      <Icon name="add" />
      {t('contacts.new')}
    </button>
  {/if}
  <div class="accounts">
    {#each app.accounts.filter((item) => item.contacts === true || lacks(item, 'contacts')) as account (account.id)}
      <AccountGroup
        {account}
        bind:closed={app.prefs.closedInContacts}
        oncontextmenu={(event) => openMenu(event, account)}
      >
        {#each listsOf(account) as list (list.id)}
          <label class="nav-item" oncontextmenu={(event) => openMenu(event, account, list)}>
            <input
              type="checkbox"
              class="checkbox"
              style:--color={account.color}
              checked={list.visible}
              onchange={(event) => toggle(list.id, event.currentTarget.checked)}
            />
            <span class="label">{list.name}</span>
            {#if list.readOnly}
              <span class="lock" role="img" aria-label={t('calendar.readOnly')} title={t('calendar.readOnly')}>
                <Icon name="lock" size={16} />
              </span>
            {/if}
          </label>
        {/each}
        {#if account.contacts === null}
          <p>{t('contacts.notAllowed')}</p>
          <button type="button" class="button text" onclick={() => (app.accountOpen = { account })}
            >{t('tasks.allow')}</button
          >
        {:else if listsOf(account).length === 0}
          <button
            type="button"
            class="button text"
            onclick={() => (task = { kind: 'create', account, of: 'contactList' })}
            >{t('contactList.create')}</button
          >
        {/if}
      </AccountGroup>
    {/each}
  </div>
</SidePanel>

{#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}
{#if task}<CollectionDialog {task} onclose={() => (task = undefined)} />{/if}

<style>
  .accounts {
    margin-top: 16px;
  }

  label {
    flex: none;
    cursor: pointer;
  }

  .lock {
    color: var(--text-3);
  }

  p {
    padding: 0 14px 4px;
    color: var(--text-2);
    font-size: 13px;
  }

  .button {
    height: auto;
    min-height: 36px;
    white-space: normal;
    text-align: start;
  }
</style>
