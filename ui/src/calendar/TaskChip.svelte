<script lang="ts">
  import type { Task } from '../lib/api'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import { tasks, toggleTask } from '../tasks/tasks.svelte'

  let { task }: { task: Task } = $props()
</script>

<div class={['chip', { done: task.completed }]}>
  <button
    type="button"
    aria-label={t(task.completed ? 'tasks.reopen' : 'tasks.complete')}
    onclick={(event) => {
      event.stopPropagation()
      void toggleTask(task)
    }}
  >
    <Icon name={task.completed ? 'done' : 'circle'} size={14} />
  </button>
  <button
    type="button"
    class="title"
    onclick={(event) => {
      event.stopPropagation()
      tasks.editing = { ...task }
    }}>{task.title}</button
  >
</div>

<style>
  .chip {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 21px;
    padding: 0 6px;
    border-radius: 7px;
    color: var(--text-2);
    font-size: 12px;
  }

  .chip:hover {
    background: var(--hover);
  }

  button:first-child {
    display: grid;
  }

  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .done .title {
    text-decoration: line-through;
  }
</style>
