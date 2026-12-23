<!-- A task in the calendar. The outline and the round box tell it from an event. -->
<script lang="ts">
  import type { Task } from '../lib/api'
  import { openMenu } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { clockText, t } from '../lib/i18n'
  import { taskMenu, tasks, toggleTask } from '../tasks/tasks.svelte'
  import { openTask } from './calendar.svelte'

  /** `placed` is for a chip that stands at its time already. */
  let { task, placed }: { task: Task; placed?: boolean } = $props()

  const color = $derived(tasks.lists.find((list) => list.id === task.listId)?.color)
</script>

<!-- The buttons inside do the same for the keyboard. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class={['chip', { done: task.completed }]}
  style:--color={color}
  oncontextmenu={(click) => openMenu(click, taskMenu(task))}
>
  <button
    type="button"
    class="check"
    role="checkbox"
    aria-checked={task.completed}
    aria-label={t('tasks.complete')}
    title={t(task.completed ? 'tasks.reopen' : 'tasks.complete')}
    onclick={(event) => {
      event.stopPropagation()
      void toggleTask(task)
    }}
  >
    <Icon name={task.completed ? 'done' : 'circle'} size={16} />
  </button>
  <button
    type="button"
    class="title"
    title={task.dueTime ? `${clockText(task.dueTime)} ${task.title}` : task.title}
    aria-label={`${t('tasks.one')}: ${task.title}`}
    onclick={(event) => {
      event.stopPropagation()
      openTask(task, event)
    }}
    >{#if task.dueTime && !placed}<span class="time">{clockText(task.dueTime)}</span>{/if}
    {task.title || t('calendar.noTitle')}</button
  >
</div>

<style>
  .chip {
    display: flex;
    align-items: center;
    height: 22px;
    overflow: hidden;
    border: 1px solid color-mix(in srgb, var(--color) 55%, var(--surface-1));
    border-radius: 6px;
    background: var(--surface-1);
    color: var(--text);
    font-size: 12px;
  }

  .chip:hover {
    background: color-mix(in srgb, var(--color) 12%, var(--surface-1));
  }

  .check {
    display: grid;
    flex: none;
    place-items: center;
    width: 22px;
    height: 100%;
    color: color-mix(in srgb, var(--color) 80%, var(--text));
  }

  .title {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding-right: 4px;
    overflow: hidden;
    font-weight: 500;
    text-align: start;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .time {
    color: var(--text-2);
  }

  .done {
    border-color: var(--outline-variant);
  }

  .done .title {
    color: var(--text-3);
    text-decoration: line-through;
  }
</style>
