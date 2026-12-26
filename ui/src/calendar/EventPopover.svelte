<script lang="ts">
  import { account, accountTitle, app } from '../lib/app.svelte'
  import { fromSeconds, toClock, toIso } from '../lib/dates'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import LinkedText from '../lib/LinkedText.svelte'
  import { dueText, newTask, saveTask, tasks } from '../tasks/tasks.svelte'
  import {
    calendar,
    calendarOf,
    canEdit,
    dayOf,
    edit,
    remove,
    save,
    setReminders,
    timeText,
    type Popover,
  } from './calendar.svelte'
  import Popup from './Popup.svelte'
  import ReminderList from './ReminderList.svelte'
  import { reminderText } from './reminders'
  import { ruleText } from './repeat'

  let { popover }: { popover: Popover } = $props()

  const { event } = $derived(popover)
  const own = $derived(calendarOf(event))
  const isDay = $derived(event.time.kind === 'allDay')
  const close = () => (calendar.popover = undefined)

  const lists = $derived(tasks.lists.filter((list) => list.visible))
  /** A new entry can become a task instead. */
  let asTask = $state(false)
  // svelte-ignore state_referenced_locally
  let listId = $state(lists[0]?.id)
  const day = $derived(
    event.time.kind === 'allDay'
      ? new Date(`${event.time.startDate}T00:00`)
      : fromSeconds(event.time.startsAt),
  )

  const due = $derived({
    dueDate: toIso(day),
    dueTime: event.time.kind === 'allDay' ? null : toClock(day),
  })

  async function submit() {
    if (!asTask || listId === undefined) return void save(event)
    if (!event.title.trim()) return
    if (await saveTask({ ...newTask(listId, event.title.trim()), ...due })) close()
  }
</script>

<Popup x={popover.x} y={popover.y} label={event.title || t('calendar.new')} onclose={close}>
  {#if event.id === null}
    <form
      onsubmit={(submitted) => {
        submitted.preventDefault()
        void submit()
      }}
    >
      <input
        type="text"
        class="title"
        placeholder={t('calendar.addTitle')}
        aria-label={t('calendar.title')}
        bind:value={popover.event.title}
      />
      {#if lists.length > 0}
        <div class="kinds" role="group" aria-label={t('calendar.kind')}>
          <button type="button" aria-pressed={!asTask} onclick={() => (asTask = false)}
            >{t('calendar.one')}</button
          >
          <button type="button" aria-pressed={asTask} onclick={() => (asTask = true)}
            >{t('tasks.one')}</button
          >
        </div>
      {/if}
      <p>{asTask ? dueText(due, true) : timeText(event, true)}</p>
      {#if asTask}
        <label class="field">
          {t('tasks.list')}
          <select bind:value={listId}>
            {#each lists as list (list.id)}
              <option value={list.id}>{accountTitle(account(list.accountId))} · {list.name}</option>
            {/each}
          </select>
        </label>
      {:else}
        <label class="field">
          {t('calendar.calendar')}
          <select bind:value={popover.event.calendarId}>
            {#each calendar.calendars.filter((item) => !item.readOnly) as item (item.id)}
              <option value={item.id}>{item.name}</option>
            {/each}
          </select>
        </label>
        <ReminderList
          {isDay}
          reminders={event.reminders}
          onchange={(reminders) => setReminders(event, reminders)}
        />
      {/if}
      <footer>
        {#if !asTask}
          <button type="button" class="button text" onclick={() => edit(event)}>
            {t('calendar.moreOptions')}
          </button>
        {/if}
        <button type="submit" class="button filled">{t('action.save')}</button>
      </footer>
    </form>
  {:else}
    <header>
      {#if canEdit(event)}
        <IconButton icon="edit" label={t('action.edit')} onclick={() => edit(event)} />
        <IconButton icon="trash" label={t('action.delete')} onclick={() => remove(event)} />
      {/if}
      <IconButton icon="close" label={t('action.close')} onclick={close} />
    </header>
    <div class="line">
      <span class="square" style:background={own?.color}></span>
      <div>
        <h2><LinkedText text={event.title} /></h2>
        <p class="when">{timeText(event, true)}</p>
      </div>
    </div>
    {#if event.series !== null}
      <p class="line">
        <Icon name="repeat" size={20} />
        <span>{event.repeat ? ruleText(event.repeat, dayOf(event)) : t('repeat.irregular')}</span>
      </p>
    {/if}
    {#if event.location}<p class="line"><Icon name="place" size={20} /><LinkedText text={event.location} /></p>{/if}
    {#if event.guests}<p class="line"><Icon name="people" size={20} />{event.guests}</p>{/if}
    {#if event.description}<p class="line"><Icon name="notes" size={20} /><LinkedText text={event.description} /></p>{/if}
    {#if canEdit(event)}
      <div class="line">
        <Icon name="bell" size={20} />
        <ReminderList
          {isDay}
          reminders={event.reminders}
          onchange={(reminders) => setReminders(event, reminders)}
        />
      </div>
    {:else if event.reminders.length > 0}
      <p class="line">
        <Icon name="bell" size={20} />{event.reminders
          .map((minutes) => reminderText(minutes, isDay, app.remindAt))
          .join('\n')}
      </p>
    {/if}
    <p class="line">
      <Icon name={own?.readOnly ? 'lock' : 'calendar'} size={20} />
      <span>{own?.name}{own?.readOnly ? ` · ${t('calendar.readOnly')}` : ''}</span>
    </p>
  {/if}
</Popup>

<style>
  .square {
    justify-self: center;
    width: 14px;
    height: 14px;
    margin-top: 7px;
    border-radius: 4px;
  }

  form {
    display: grid;
    gap: 14px;
    padding: 12px 6px 0 0;
  }

  .title {
    width: 100%;
    height: 44px;
    border: 0;
    border-bottom: 2px solid var(--primary);
    outline: 0;
    background: none;
    font-size: 22px;
  }

  .kinds {
    display: flex;
    gap: 6px;
  }

  .kinds button {
    height: 34px;
    padding: 0 16px;
    border-radius: 10px;
    color: var(--text-2);
    font-weight: 550;
  }

  .kinds button:hover {
    background: var(--hover);
  }

  .kinds [aria-pressed='true'] {
    background: var(--selected);
    color: var(--selected-text);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
