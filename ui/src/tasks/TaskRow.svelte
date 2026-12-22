<script lang="ts">
  import type { Task } from '../lib/api'
  import { openMenu } from '../lib/app.svelte'
  import { fromIso, toIso } from '../lib/dates'
  import Icon from '../lib/Icon.svelte'
  import { formats, t } from '../lib/i18n'
  import { taskMenu, tasks, toggleTask } from './tasks.svelte'

  let { task }: { task: Task } = $props()

  const today = toIso(new Date())
  const overdue = $derived(!task.completed && task.dueDate !== null && task.dueDate < today)
</script>

<li
  class={{ done: task.completed }}
  oncontextmenu={(click) => openMenu(click, taskMenu(task))}
>
  <button
    type="button"
    class="check"
    aria-label={t(task.completed ? 'tasks.reopen' : 'tasks.complete')}
    onclick={() => toggleTask(task)}
  >
    <Icon name={task.completed ? 'done' : 'circle'} />
  </button>
  <button type="button" class="text" onclick={() => (tasks.editing = { ...task })}>
    <span class="title">{task.title || t('calendar.noTitle')}</span>
    {#if task.notes}<span class="notes">{task.notes}</span>{/if}
    {#if task.dueDate}
      <span class={['due', { overdue }]}>
        {task.dueDate === today ? t('date.today') : formats.day(fromIso(task.dueDate))}
      </span>
    {/if}
  </button>
</li>

<style>
  li {
    display: flex;
    border-radius: 14px;
  }

  li:hover {
    background: var(--hover);
  }

  .check {
    display: grid;
    flex: none;
    place-items: start center;
    width: 40px;
    padding-top: 7px;
    color: var(--text-2);
  }

  .check:hover,
  .done .check {
    color: var(--primary);
  }

  .text {
    display: grid;
    flex: 1;
    justify-items: start;
    min-width: 0;
    padding: 8px 12px 8px 0;
    text-align: start;
    overflow-wrap: anywhere;
  }

  .done .title {
    color: var(--text-3);
    text-decoration: line-through;
  }

  .notes {
    color: var(--text-2);
    font-size: 12px;
  }

  .due {
    margin-top: 4px;
    padding: 1px 8px;
    border-radius: 8px;
    background: var(--surface-3);
    color: var(--text-2);
    font-size: 12px;
  }

  .due.overdue {
    color: var(--danger);
  }
</style>
