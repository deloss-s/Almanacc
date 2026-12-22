<!-- The card of a task that was clicked in the calendar. -->
<script lang="ts">
  import { account, accountTitle } from '../lib/app.svelte'
  import { fromIso, toIso } from '../lib/dates'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { formats, t } from '../lib/i18n'
  import { removeTask, tasks, toggleTask } from '../tasks/tasks.svelte'
  import { calendar, type TaskPlace } from './calendar.svelte'
  import Popup from './Popup.svelte'

  let { place }: { place: TaskPlace } = $props()

  const task = $derived(tasks.items.find((item) => item.id === place.id))
  const list = $derived(tasks.lists.find((item) => item.id === task?.listId))
  const owner = $derived(list && account(list.accountId))
  const overdue = $derived(
    task?.dueDate && !task.completed && task.dueDate < toIso(calendar.now),
  )
  const close = () => (calendar.task = undefined)
</script>

{#if task}
  <Popup x={place.x} y={place.y} label={task.title} onclose={close}>
    <header>
      <span class="kind"><Icon name="tasks" size={16} />{t('tasks.one')}</span>
      <IconButton
        icon="edit"
        label={t('tasks.edit')}
        onclick={() => {
          close()
          tasks.editing = { ...task }
        }}
      />
      <IconButton
        icon="trash"
        label={t('action.delete')}
        onclick={() => {
          close()
          void removeTask(task)
        }}
      />
      <IconButton icon="close" label={t('action.close')} onclick={close} />
    </header>
    <div class="line">
      <button
        type="button"
        class="check"
        role="checkbox"
        aria-checked={task.completed}
        aria-label={t('tasks.complete')}
        style:--account={owner?.color}
        onclick={() => toggleTask(task)}
      >
        <Icon name={task.completed ? 'done' : 'circle'} size={26} />
      </button>
      <div>
        <h2 class={{ done: task.completed }}>{task.title || t('calendar.noTitle')}</h2>
        {#if task.dueDate}
          <p class={['when', { overdue }]}>{formats.fullDay(fromIso(task.dueDate))}</p>
        {/if}
      </div>
    </div>
    {#if task.notes}<p class="line"><Icon name="notes" size={20} />{task.notes}</p>{/if}
    <p class="line">
      <Icon name="list" size={20} />
      <span>
        {list?.name}
        {#if accountTitle(owner) !== list?.name}<small>{accountTitle(owner)}</small>{/if}
      </span>
    </p>
    <footer>
      <button
        type="button"
        class={['button', task.completed ? 'text' : 'filled']}
        onclick={() => toggleTask(task)}
      >
        {t(task.completed ? 'tasks.reopen' : 'tasks.complete')}
      </button>
    </footer>
  </Popup>
{/if}

<style>
  .kind {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 6px;
    color: var(--text-2);
    font-weight: 600;
    font-size: 12px;
  }

  .check {
    display: grid;
    place-items: start center;
    align-self: start;
    padding-top: 1px;
    color: var(--account);
  }

  .done {
    color: var(--text-2);
    text-decoration: line-through;
  }

  .overdue {
    color: var(--danger);
  }

  small {
    display: block;
    color: var(--text-2);
    font-size: 12px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    margin-top: 14px;
    padding-right: 8px;
  }
</style>
