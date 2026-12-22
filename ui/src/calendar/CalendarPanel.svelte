<script lang="ts">
  import * as api from '../lib/api'
  import { app, attempt, accountTitle, calendarAccounts, reload } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import Menu, { type MenuItem, type MenuState } from '../lib/Menu.svelte'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import CollectionDialog, { type CollectionTask } from '../shell/CollectionDialog.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import { calendar, edit, newEvent, refreshCalendar } from './calendar.svelte'
  import MiniMonth from './MiniMonth.svelte'

  const toggle = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setCalendarVisible(id, visible)
      await refreshCalendar()
    })

  /** Hides or shows all calendars of an account and keeps which of them are chosen. */
  const toggleAccount = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setCalendarsVisible(id, visible)
      await reload()
    })

  let menu = $state<MenuState>()
  let task = $state<CollectionTask>()

  function openMenu(event: MouseEvent, account: api.Account, item?: api.Calendar) {
    event.preventDefault()
    const open = (kind: CollectionTask['kind']) => () =>
      (task = { kind, account, of: 'calendar', item: kind === 'create' ? undefined : item })
    const items: MenuItem[] = [
      { icon: 'add', label: t('calendar.create'), run: open('create') },
      {
        icon: 'settings',
        label: t('account.settings'),
        run: () => (app.accountOpen = { account }),
      },
    ]
    if (item) {
      items.splice(1)
      items.unshift({ icon: 'edit', label: t('calendar.change'), run: open('edit') })
      if (!item.isMain)
        items.push({ icon: 'trash', label: t('calendar.delete'), run: open('delete') })
    }
    menu = { x: event.clientX, y: event.clientY, items }
  }
</script>

<SidePanel label={t('calendar.calendars')}>
  {#if !app.narrow}
    <button type="button" class="new-button" onclick={() => edit(newEvent())}>
      <Icon name="add" />
      {t('calendar.new')}
    </button>
  {/if}
  <MiniMonth />
  {#each calendarAccounts() as account (account.id)}
    <AccountGroup {account} bind:closed={app.prefs.closedInCalendar} oncontextmenu={(event) => openMenu(event, account)}>
      {#snippet end()}
        <input
          type="checkbox"
          role="switch"
          title={t('calendar.showAccount', { name: accountTitle(account) })}
          aria-label={t('calendar.showAccount', { name: accountTitle(account) })}
          checked={account.calendarsVisible}
          onchange={(event) => toggleAccount(account.id, event.currentTarget.checked)}
        />
      {/snippet}
    {#each calendar.calendars.filter((item) => item.accountId === account.id) as item (item.id)}
      <label
        class={['nav-item', { off: !account.calendarsVisible }]}
        oncontextmenu={(event) => openMenu(event, account, item)}
      >
        <input
          type="checkbox"
          class="checkbox"
          style:--color={item.color}
          checked={item.visible}
          disabled={!account.calendarsVisible}
          onchange={(event) => toggle(item.id, event.currentTarget.checked)}
        />
        <span class="label">{item.name}</span>
        {#if item.readOnly}
          <span class="lock" role="img" aria-label={t('calendar.readOnly')} title={t('calendar.readOnly')}>
            <Icon name="lock" size={16} />
          </span>
        {/if}
      </label>
    {:else}
      <button
        type="button"
        class="button text"
        onclick={() => (task = { kind: 'create', account, of: 'calendar' })}
        >{t('calendar.create')}</button
      >
    {/each}
    </AccountGroup>
  {/each}
</SidePanel>

{#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}
{#if task}<CollectionDialog {task} onclose={() => (task = undefined)} />{/if}

<style>
  label {
    flex: none;
    height: 36px;
    cursor: pointer;
  }

  .off {
    cursor: default;
    opacity: 0.45;
  }

  .lock {
    color: var(--text-3);
  }
</style>
