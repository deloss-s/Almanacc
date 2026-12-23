<script lang="ts">
  import type { Task } from '../lib/api'
  import { account, accountTitle } from '../lib/app.svelte'
  import { addDays, toIso } from '../lib/dates'
  import DatePicker from '../lib/DatePicker.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import TimePicker from '../lib/TimePicker.svelte'
  import { removeTask, saveTask, tasks } from './tasks.svelte'

  let { task }: { task: Task } = $props()

  const label = $derived(t(task.id === null ? 'tasks.new' : 'tasks.edit'))
  const list = $derived(tasks.lists.find((item) => item.id === task.listId))
  const owner = $derived(list && account(list.accountId))
  const close = () => (tasks.editing = undefined)
  const today = new Date()
</script>

<Dialog {label} width={520} onclose={close}>
  <form
    style:--color={list?.color}
    onsubmit={(event) => {
      event.preventDefault()
      if (task.title.trim()) void saveTask(task)
    }}
  >
    <header>
      <h2>{label}</h2>
      {#if task.id !== null}
        <IconButton icon="trash" label={t('action.delete')} onclick={() => removeTask(task)} />
      {/if}
      <IconButton icon="close" label={t('action.close')} onclick={close} />
    </header>

    <button
      type="button"
      class="check"
      role="checkbox"
      aria-checked={task.completed}
      aria-label={t('tasks.isCompleted')}
      title={t(task.completed ? 'tasks.reopen' : 'tasks.complete')}
      onclick={() => (task.completed = !task.completed)}
    >
      <Icon name={task.completed ? 'done' : 'circle'} size={26} />
    </button>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      type="text"
      class={['title', { done: task.completed }]}
      required
      autofocus={task.id === null}
      autocomplete="off"
      maxlength="1024"
      placeholder={t('calendar.addTitle')}
      aria-label={t('tasks.title')}
      bind:value={task.title}
    />

    <Icon name="clock" />
    <div class="due">
      <DatePicker
        chip
        value={task.dueDate}
        label={t('tasks.due')}
        placeholder={t('tasks.addDate')}
        onchange={(day) => (task.dueDate = day)}
      />
      {#if task.dueDate}
        <TimePicker
          chip
          value={task.dueTime}
          label={t('tasks.time')}
          placeholder={t('tasks.addTime')}
          onchange={(time) => (task.dueTime = time)}
        />
        <IconButton
          icon="close"
          size={18}
          label={t(task.dueTime ? 'tasks.noTime' : 'tasks.noDate')}
          onclick={() => {
            if (task.dueTime) task.dueTime = null
            else task.dueDate = null
          }}
        />
      {:else}
        <button type="button" class="picker chip" onclick={() => (task.dueDate = toIso(today))}>
          {t('date.today')}
        </button>
        <button
          type="button"
          class="picker chip"
          onclick={() => (task.dueDate = toIso(addDays(today, 1)))}
        >
          {t('date.tomorrow')}
        </button>
      {/if}
      {#if task.dueTime && owner?.kind === 'google'}
        <p>{t('tasks.timeStays')}</p>
      {/if}
    </div>

    <Icon name="notes" />
    <textarea
      rows="4"
      maxlength="8192"
      placeholder={t('tasks.addNotes')}
      aria-label={t('tasks.notes')}
      bind:value={task.notes}
    ></textarea>

    <Icon name="list" />
    <div class="list">
      <span class="dot"></span>
      <select aria-label={t('tasks.list')} bind:value={task.listId}>
        {#each tasks.lists as item (item.id)}
          <option value={item.id}>{item.name} · {accountTitle(account(item.accountId))}</option>
        {/each}
      </select>
    </div>

    <footer>
      <button type="button" class="button text" onclick={close}>{t('action.cancel')}</button>
      <button type="submit" class="button filled" disabled={!task.title.trim()}>
        {t('action.save')}
      </button>
    </footer>
  </form>
</Dialog>

<style>
  form {
    display: grid;
    grid-template-columns: 28px minmax(0, 1fr);
    gap: 18px 14px;
  }

  header {
    display: flex;
    grid-column: 1 / -1;
    align-items: center;
    gap: 2px;
    margin: -8px -8px -8px 0;
  }

  h2 {
    flex: 1;
    color: var(--text-2);
    font-weight: 550;
    font-size: 14px;
  }

  form > :global(svg) {
    justify-self: center;
    margin-top: 7px;
    color: var(--text-2);
  }

  .check {
    display: grid;
    place-items: center;
    height: 44px;
    color: color-mix(in srgb, var(--color, var(--primary)) 80%, var(--text));
  }

  .title {
    width: 100%;
    height: 44px;
    border: 0;
    border-bottom: 1px solid var(--outline);
    outline: 0;
    background: none;
    font-size: 22px;
  }

  .title:focus {
    border-bottom: 2px solid var(--primary);
  }

  .done {
    color: var(--text-2);
    text-decoration: line-through;
  }

  .due {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  p {
    width: 100%;
    color: var(--text-2);
    font-size: 12px;
  }

  textarea,
  select {
    width: 100%;
    border: 0;
    border-radius: 10px;
    background-color: color-mix(in srgb, var(--text) 8%, transparent);
    color: var(--text);
    font-size: 14px;
  }

  textarea {
    padding: 9px 12px;
    resize: vertical;
  }

  .list {
    position: relative;
  }

  select {
    height: 36px;
    padding-left: 34px;
    text-overflow: ellipsis;
  }

  .dot {
    position: absolute;
    top: 12px;
    left: 12px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--color);
    pointer-events: none;
  }

  footer {
    display: flex;
    grid-column: 1 / -1;
    justify-content: flex-end;
    gap: 8px;
  }

  footer :disabled {
    opacity: 0.5;
  }

  @media (pointer: coarse) {
    textarea,
    select {
      font-size: 16px;
    }
  }
</style>
