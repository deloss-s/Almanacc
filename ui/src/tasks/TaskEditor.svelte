<script lang="ts">
  import type { Task } from '../lib/api'
  import { account, accountTitle } from '../lib/app.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import { t } from '../lib/i18n'
  import { removeTask, saveTask, tasks } from './tasks.svelte'

  let { task }: { task: Task } = $props()

  const close = () => (tasks.editing = undefined)
</script>

<Dialog label={t('tasks.edit')} onclose={close}>
  <form
    onsubmit={(event) => {
      event.preventDefault()
      if (task.title.trim()) void saveTask(task)
    }}
  >
    <h2>{t('tasks.edit')}</h2>
    <label class="field">
      {t('tasks.title')}<input type="text" required maxlength="1024" bind:value={task.title} />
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
      <button type="button" class="button text danger" onclick={() => removeTask(task)}>
        {t('action.delete')}
      </button>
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

  footer {
    display: flex;
    gap: 8px;
  }

  footer span {
    flex: 1;
  }
</style>
