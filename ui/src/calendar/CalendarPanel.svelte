<script lang="ts">
  import * as api from '../lib/api'
  import { app, attempt, accountTitle, calendarAccounts, reload, showSnackbar, hasDrawer } from '../lib/app.svelte'
  import { chooseFiles, importFiles } from '../lib/files'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import Menu, { type MenuItem, type MenuState } from '../lib/Menu.svelte'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import CollectionDialog, { type CollectionTask } from '../shell/CollectionDialog.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import { listMenu } from '../tasks/menu'
  import { refreshTasks, tasks } from '../tasks/tasks.svelte'
  import { calendar, edit, newEvent, refreshCalendar } from './calendar.svelte'
  import MiniMonth from './MiniMonth.svelte'

  const toggle = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setCalendarVisible(id, visible)
      await refreshCalendar()
    })

  const toggleList = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setTaskListVisible(id, visible)
      await refreshTasks()
    })

  const exportCalendar = (item: api.Calendar) =>
    attempt(async () => {
      showSnackbar({ text: t('calendar.exporting', { name: item.name }) }, 60)
      const path = await api.exportCalendar(item.id)
      showSnackbar({ text: t('message.saved', { path }) })
    })

  const importCalendar = (item: api.Calendar) =>
    chooseFiles('.ics,.ical,text/calendar', (files) =>
      importFiles(item.name, files, (text) => api.importCalendar(item.id, text), refreshCalendar),
    )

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
    const start = (kind: CollectionTask['kind']) => () =>
      (task = { kind, account, of: 'calendar', item: kind === 'create' ? undefined : item })
    const items: MenuItem[] = [{ icon: 'add', label: t('calendar.create'), run: start('create') }]
    if (item) {
      items.unshift({ icon: 'edit', label: t('calendar.change'), run: start('edit') })
      items.push({
        icon: 'download',
        label: t('calendar.export'),
        run: () => exportCalendar(item),
      })
      if (!item.readOnly)
        items.push({
          icon: 'upload',
          label: t('calendar.import'),
          run: () => importCalendar(item),
        })
      if (!item.isMain)
        items.push({ icon: 'trash', label: t('calendar.delete'), run: start('delete') })
    } else {
      if (account.calendar !== true) items.pop()
      if (account.tasks === true)
        items.push({
          icon: 'add',
          label: t('list.create'),
          run: () => (task = { kind: 'create', account, of: 'list' }),
        })
      items.push({
        icon: 'settings',
        label: t('account.settings'),
        run: () => (app.accountOpen = { account }),
      })
    }
    menu = { x: event.clientX, y: event.clientY, items }
  }

  function openListMenu(event: MouseEvent, account: api.Account, item: api.TaskList) {
    event.preventDefault()
    const items = listMenu(account, item, (chosen) => (task = chosen))
    menu = { x: event.clientX, y: event.clientY, items }
  }
</script>

{#snippet heading(title: string, create: string, run: () => void)}
  <h3>
    {title}
    <IconButton icon="add" size={16} label={create} onclick={run} />
  </h3>
{/snippet}

<SidePanel label={t('calendar.calendars')}>
  {#if !hasDrawer()}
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
    {#if account.calendar === true}
      {@render heading(t('calendar.calendars'), t('calendar.create'), () =>
        (task = { kind: 'create', account, of: 'calendar' }))}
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
    {/each}
    {/if}
    {#if account.tasks === true}
      {@render heading(t('section.tasks'), t('list.create'), () =>
        (task = { kind: 'create', account, of: 'list' }))}
      {#each tasks.lists.filter((item) => item.accountId === account.id) as item (item.id)}
        <label class="nav-item" oncontextmenu={(event) => openListMenu(event, account, item)}>
          <input
            type="checkbox"
            class="checkbox"
            style:--color={account.color}
            checked={item.visible}
            onchange={(event) => toggleList(item.id, event.currentTarget.checked)}
          />
          <span class="label">{item.name}</span>
        </label>
      {/each}
    {/if}
    </AccountGroup>
  {/each}
</SidePanel>

{#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}
{#if task}<CollectionDialog {task} onclose={() => (task = undefined)} />{/if}

<style>
  h3 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 30px;
    padding: 0 6px 0 14px;
    color: var(--text-2);
    font-weight: 600;
    font-size: 12px;
  }

  h3 > :global(button) {
    width: 28px;
    height: 28px;
  }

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
