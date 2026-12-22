<script lang="ts">
  import type * as api from '../lib/api'
  import { lacks } from '../lib/accounts'
  import { app, hasDrawer } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import ManageButton from '../shell/ManageButton.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import { contacts, editContact, newContact } from './contacts.svelte'

  function show(listId?: number) {
    contacts.only = listId
    app.drawerOpen = false
  }

  const listsOf = (account: api.Account) =>
    contacts.lists.filter((list) => list.accountId === account.id && list.visible)

</script>

<SidePanel label={t('contacts.lists')}>
  {#if !hasDrawer()}
    <button type="button" class="new-button" onclick={() => editContact(newContact())}>
      <Icon name="add" />
      {t('contacts.new')}
    </button>
  {/if}
  <div class="accounts">
    <button
      type="button"
      class="nav-item"
      aria-current={contacts.only === undefined ? 'true' : undefined}
      onclick={() => show()}
    >
      <Icon name="contacts" size={20} />
      <span class="label">{t('contacts.all')}</span>
    </button>
    {#each app.accounts.filter((item) => item.contacts === true || lacks(item, 'contacts')) as account (account.id)}
      <AccountGroup
        {account}
        bind:closed={app.prefs.closedInContacts}
      >
        {#each listsOf(account) as list (list.id)}
          <button
            type="button"
            class="nav-item"
            aria-current={contacts.only === list.id ? 'true' : undefined}
            onclick={() => show(list.id)}
          >
            <Icon name="people" size={20} />
            <span class="label">{list.name}</span>
          </button>
        {/each}
        {#if account.contacts === null}
          <p>{t('contacts.notAllowed')}</p>
          <button type="button" class="button text" onclick={() => (app.accountOpen = { account })}
            >{t('tasks.allow')}</button
          >
        {/if}
      </AccountGroup>
    {/each}
  </div>
  <ManageButton />
</SidePanel>

<style>
  .accounts {
    margin-top: 16px;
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
