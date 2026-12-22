<script lang="ts">
  import type { Task } from '../lib/api'
  import { account, accountTitle } from '../lib/app.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import { t } from '../lib/i18n'
  import { removeTask, saveTask, tasks } from './tasks.svelte'

  let { task }: { task: Task } = $props()

  const label = $derived(t(task.id === null ? 'tasks.new' : 'tasks.edit'))
  const close = () => (tasks.editing = undefined)
</script>

<Dialog {label} onclose={close}>
  <form
    onsubmit={(event) => {
      event.preventDefault()
      if (task.title.trim()) void saveTask(task)
    }}
  >
    <h2>{label}</h2>
    {#if task.id !== null}
      <label class="completed">
        <input type="checkbox" class="checkbox" bind:checked={task.completed} />
        {t('tasks.isCompleted')}
      </label>
    {/if}
    <label class="field">
      {t('tasks.title')}<!-- svelte-ignore a11y_autofocus -->
      <input type="text" required autofocus={task.id === null} maxlength="1024" bind:value={task.title} />
    </label>
    <label class="field">
      {t('tasks.notes')}<textarea rows="3" maxlength="8192" bind:value={task.notes}></textarea>
    </label>
    <label class="field">
      {t('tasks.due')}
      <input
        type="date"
        value={task.dueDate ?? ''}
        onchange={(event) => (task.dueDate = event.currentTarget.value || null)}
      />
    </label>
    <label class="field">
      {t('tasks.list')}
      <select bind:value={task.listId}>
        {#each tasks.lists as list (list.id)}
          <option value={list.id}>{accountTitle(account(list.accountId))} · {list.name}</option>
        {/each}
      </select>
    </label>
    <footer>
      {#if task.id !== null}
        <button type="button" class="button text danger" onclick={() => removeTask(task)}>
          {t('action.delete')}
        </button>
      {/if}
      <span></span>
      <button type="button" class="button text" onclick={close}>{t('action.cancel')}</button>
      <button type="submit" class="button filled">{t('action.save')}</button>
    </footer>
  </form>
</Dialog>

<style>
  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
  }

  h2 {
    font-size: 22px;
  }

  .completed {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 40px;
    padding: 0 14px;
    border-radius: 12px;
    background: var(--surface-3);
    font-weight: 550;
    cursor: pointer;
  }

  footer {
    display: flex;
    gap: 8px;
  }

  footer span {
    flex: 1;
  }
</style>
