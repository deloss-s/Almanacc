<!-- The calendars, task lists or contact lists of an account, with everything that can be done with them. -->
<script lang="ts">
  import { calendar, refreshCalendar } from '../calendar/calendar.svelte'
  import {
    contacts,
    exportContacts,
    importContacts,
    refreshContacts,
  } from '../contacts/contacts.svelte'
  import type { Service } from '../lib/accounts'
  import * as api from '../lib/api'
  import { accountTitle, app, attempt, showSnackbar } from '../lib/app.svelte'
  import { chooseFiles, exportFile, importFiles } from '../lib/files'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import Menu, { type MenuItem, type MenuState } from '../lib/Menu.svelte'
  import { refreshTasks, tasks } from '../tasks/tasks.svelte'
  import CollectionDialog, { type CollectionTask } from './CollectionDialog.svelte'

  let { account, service }: { account: api.Account; service: Exclude<Service, 'mail'> } = $props()

  interface Row {
    id: number
    name: string
    color: string
    visible: boolean
    readOnly: boolean
    show: (visible: boolean) => Promise<unknown>
    actions: MenuItem[]
  }

  let menu = $state<MenuState>()
  let task = $state<CollectionTask>()

  // Only the calendar itself loads the calendars.
  $effect(() => {
    void app.revision
    if (service === 'calendar') void attempt(refreshCalendar)
  })

  const exportCalendar = (item: api.Calendar) =>
    attempt(async () => {
      showSnackbar({ text: t('calendar.exporting', { name: item.name }) }, 60)
      await exportFile(() => api.exportCalendar(item.id))
    })

  const importCalendar = (item: api.Calendar) =>
    chooseFiles('.ics,.ical,text/calendar', (files) =>
      importFiles(item.name, files, (text) => api.importCalendar(item.id, text), refreshCalendar),
    )

  function calendarRow(item: api.Calendar): Row {
    const start = (kind: 'edit' | 'delete') => () =>
      (task = { kind, account, of: 'calendar', item })
    const actions: MenuItem[] = [
      { icon: 'edit', label: t('calendar.change'), run: start('edit') },
      { icon: 'download', label: t('calendar.export'), run: () => exportCalendar(item) },
    ]
    if (!item.readOnly)
      actions.push({
        icon: 'upload',
        label: t('calendar.import'),
        run: () => importCalendar(item),
      })
    if (!item.isMain)
      actions.push({ icon: 'trash', label: t('calendar.delete'), run: start('delete') })
    const show = async (visible: boolean) => {
      await api.setCalendarVisible(item.id, visible)
      await refreshCalendar()
    }
    return { ...item, show, actions }
  }

  function taskRow(item: api.TaskList): Row {
    const start = (kind: 'edit' | 'delete') => () => (task = { kind, account, of: 'list', item })
    const show = async (visible: boolean) => {
      await api.setTaskListVisible(item.id, visible)
      await refreshTasks()
    }
    return {
      ...item,
      color: account.color,
      readOnly: false,
      show,
      actions: [
        { icon: 'edit', label: t('list.edit'), run: start('edit') },
        { icon: 'trash', label: t('list.delete'), run: start('delete') },
      ],
    }
  }

  function contactRow(item: api.ContactList): Row {
    const start = (kind: 'edit' | 'delete') => () =>
      (task = { kind, account, of: 'contactList', item })
    const own = !item.isMain && !item.readOnly
    const actions: MenuItem[] = []
    if (own) actions.push({ icon: 'edit', label: t('contactList.edit'), run: start('edit') })
    actions.push({
      icon: 'download',
      label: t('contacts.export'),
      run: () => exportContacts(account.id, item, item.name),
    })
    if (!item.readOnly)
      actions.push({ icon: 'upload', label: t('contacts.import'), run: () => importContacts(item) })
    if (own) actions.push({ icon: 'trash', label: t('contactList.delete'), run: start('delete') })
    const show = async (visible: boolean) => {
      await api.setContactListVisible(item.id, visible)
      await refreshContacts()
    }
    return { ...item, color: account.color, show, actions }
  }

  const isOwn = (item: { accountId: number }) => item.accountId === account.id
  const rows = $derived(
    {
      calendar: () => calendar.calendars.filter(isOwn).map(calendarRow),
      tasks: () => tasks.lists.filter(isOwn).map(taskRow),
      contacts: () => contacts.lists.filter(isOwn).map(contactRow),
    }[service](),
  )

  const create = () =>
    (task = {
      kind: 'create',
      account,
      of: ({ calendar: 'calendar', tasks: 'list', contacts: 'contactList' } as const)[service],
    })
  const createLabel = $derived(
    t(
      ({ calendar: 'calendar.create', tasks: 'list.create', contacts: 'contactList.create' } as const)[
        service
      ],
    ),
  )
</script>

<ul aria-label={t(`section.${service}`)}>
  {#each rows as row (row.id)}
    <li>
      <label>
        <input
          type="checkbox"
          class="checkbox"
          style:--color={row.color}
          checked={row.visible}
          onchange={(event) => {
            const { checked } = event.currentTarget
            void attempt(() => row.show(checked))
          }}
        />
        <span class="name">{row.name}</span>
        {#if row.readOnly}
          <span class="lock" role="img" aria-label={t('calendar.readOnly')} title={t('calendar.readOnly')}>
            <Icon name="lock" size={16} />
          </span>
        {/if}
      </label>
      <IconButton
        icon="more"
        label={t('list.more', { list: row.name })}
        onclick={(event) =>
          (menu = { x: event.clientX, y: event.clientY, items: row.actions })}
      />
    </li>
  {/each}
</ul>
<div class="buttons">
  <button type="button" class="button text" onclick={create}>
    <Icon name="add" size={18} />{createLabel}
  </button>
  {#if service === 'contacts' && rows.length > 1}
    <button
      type="button"
      class="button text"
      onclick={() => exportContacts(account.id, undefined, accountTitle(account))}
    >
      <Icon name="download" size={18} />{t('contacts.exportAll')}
    </button>
  {/if}
</div>

{#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}
{#if task}<CollectionDialog {task} onclose={() => (task = undefined)} />{/if}

<style>
  li,
  label {
    display: flex;
    align-items: center;
  }

  label {
    flex: 1;
    gap: 12px;
    min-width: 0;
    min-height: 40px;
    cursor: pointer;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .lock {
    flex: none;
    color: var(--text-3);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    margin-left: -10px;
  }

  .button {
    gap: 6px;
    padding: 0 12px;
  }
</style>
