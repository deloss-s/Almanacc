<script lang="ts" module>
  import type { Account, Calendar, ContactList, TaskList } from '../lib/api'

  /** What to do with a calendar, a task list or a contact list. A new one has no `item`. */
  export type CollectionTask = {
    kind: 'create' | 'edit' | 'delete'
    account: Account
  } & (
    | { of: 'calendar'; item?: Calendar }
    | { of: 'list'; item?: TaskList }
    | { of: 'contactList'; item?: ContactList }
  )
</script>

<script lang="ts">
  import * as api from '../lib/api'
  import { accountTitle, reload } from '../lib/app.svelte'
  import { contacts } from '../contacts/contacts.svelte'
  import ColorPicker from '../lib/ColorPicker.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import { t } from '../lib/i18n'

  let { task, onclose }: { task: CollectionTask; onclose: () => void } = $props()

  // The dialog is made anew for each task.
  // svelte-ignore state_referenced_locally
  const { kind, account, of, item } = task
  // svelte-ignore state_referenced_locally
  const colored = task.of === 'contactList' ? undefined : task.item
  const before = colored?.color ?? account.color
  let name = $state(item?.name ?? '')
  let color = $state(before)
  let busy = $state(false)
  let problem = $state('')

  const title = t(of === 'calendar' && kind === 'edit' ? 'calendar.change' : `${of}.${kind}`)
  const setColor = of === 'list' ? api.setTaskListColor : api.setCalendarColor
  const change = (wanted: api.CollectionChange) =>
    ({
      calendar: api.changeCalendar,
      list: api.changeTaskList,
      contactList: api.changeContactList,
    })[of](account.id, wanted)

  const warning = () => {
    if (of === 'contactList') {
      const hasMain = contacts.lists.some((list) => list.accountId === account.id && list.isMain)
      return t(hasMain ? 'contactList.deleteLabel' : 'contactList.deleteText', {
        name: item?.name ?? '',
      })
    }
    if (account.kind === 'caldav') return t('collection.deleteAll', { name: item?.name ?? '' })
    if (of === 'list') return t('list.deleteText', { name: item?.name ?? '' })
    return t(account.kind === 'google' ? 'calendar.deleteGoogle' : 'calendar.deleteText', {
      name: item?.name ?? '',
    })
  }

  async function run(work: () => Promise<unknown>) {
    if (busy) return
    busy = true
    problem = ''
    try {
      await work()
      onclose()
      await reload()
    } catch (reason) {
      problem = String(reason)
    }
    busy = false
  }

  const submit = () =>
    run(async () => {
      if (!item) {
        // A list without a color of its own follows the account.
        const own = of === 'calendar' || (of === 'list' && color !== before)
        await change({ kind: 'create', name, color: own ? color : null })
      } else if (kind === 'delete') {
        await change({ kind: 'delete', id: item.id })
      } else {
        if (name.trim() !== item.name) await change({ kind: 'rename', id: item.id, name })
        if (colored && color !== before) await setColor(item.id, color)
      }
    })
</script>

<Dialog label={title} onclose={() => !busy && onclose()} width={400}>
  <form
    onsubmit={(event) => {
      event.preventDefault()
      void submit()
    }}
  >
    <h2>{title}</h2>
    {#if kind === 'delete'}
      <p>{warning()}</p>
    {:else}
      <label class="field">
        {t('collection.name', { account: accountTitle(account) })}
        <!-- svelte-ignore a11y_autofocus -->
        <input
          type="text"
          required
          autofocus
          autocomplete="off"
          maxlength="200"
          disabled={busy}
          bind:value={name}
        />
      </label>
      {#if of !== 'contactList'}
        <ColorPicker bind:value={color} />
        {#if of === 'list' || colored}<p class="hint">{t('calendar.colorHint')}</p>{/if}
      {/if}
    {/if}
    {#if problem}<p class="problem" role="alert">{t('error.title', { reason: problem })}</p>{/if}
    <footer>
      {#if kind === 'edit' && colored?.ownColor}
        <button
          type="button"
          class="button text original"
          disabled={busy}
          onclick={() => run(() => setColor(colored.id, null))}
          >{t(of === 'list' ? 'list.originalColor' : 'calendar.originalColor')}</button
        >
      {/if}
      <button type="button" class="button text" disabled={busy} onclick={onclose}
        >{t('action.cancel')}</button
      >
      <button
        type="submit"
        class={['button', kind === 'delete' ? 'text danger' : 'filled']}
        disabled={busy}
        >{t(busy ? 'folder.busy' : kind === 'delete' ? 'action.delete' : 'action.save')}</button
      >
    </footer>
  </form>
</Dialog>

<style>
  form {
    display: grid;
    gap: 14px;
  }

  h2 {
    font-size: 20px;
  }

  p {
    overflow-wrap: anywhere;
  }

  .hint {
    color: var(--text-2);
    font-size: 12px;
  }

  .problem {
    color: var(--danger);
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }

  .original {
    margin-right: auto;
  }
</style>
