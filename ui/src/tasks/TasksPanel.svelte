<script lang="ts">
  import type { Account, TaskList } from '../lib/api'
  import { lacksTasks } from '../lib/accounts'
  import { accountTitle, app } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import Menu, { type MenuState } from '../lib/Menu.svelte'
  import CollectionDialog, { type CollectionTask } from '../shell/CollectionDialog.svelte'
  import TaskRow from './TaskRow.svelte'
  import { newTask, saveTask, tasks } from './tasks.svelte'

  /** Text of the new task by list. */
  let drafts = $state<Record<number, string>>({})

  async function add(listId: number) {
    const title = drafts[listId]?.trim()
    if (title && (await saveTask(newTask(listId, title)))) drafts[listId] = ''
  }

  let menu = $state<MenuState>()
  let task = $state<CollectionTask>()

  function openMenu(event: MouseEvent, account: Account, item: TaskList) {
    event.preventDefault()
    const open = (kind: CollectionTask['kind']) => () =>
      (task = { kind, account, of: 'list', item: kind === 'create' ? undefined : item })
    menu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        { icon: 'edit', label: t('list.edit'), run: open('edit') },
        { icon: 'add', label: t('list.create'), run: open('create') },
        { icon: 'trash', label: t('list.delete'), run: open('delete') },
      ],
    }
  }
</script>

<section class="surface" aria-label={t('section.tasks')}>
  <header>
    {#if app.narrow}
      <IconButton icon="menu" label={t('panel.toggle')} onclick={() => (app.drawerOpen = true)} />
    {/if}
    <h1>{t('section.tasks')}</h1>
    {#if !app.narrow}
      <IconButton
        icon="close"
        label={t('tasks.hide')}
        onclick={() => (app.prefs.tasksOpen = false)}
      />
    {/if}
  </header>
  <div class="lists">
    {#each app.accounts as account (account.id)}
      {const lists = $derived(tasks.lists.filter((list) => list.accountId === account.id))}
      {#each lists as list (list.id)}
        {const items = $derived(tasks.items.filter((task) => task.listId === list.id))}
        {const done = $derived(items.filter((task) => task.completed))}
        <h2 class="panel-title" oncontextmenu={(event) => openMenu(event, account, list)}>
          <span class="dot" style:background={account.color}></span>
          <span class="name">
            {list.name === accountTitle(account) ? list.name : `${accountTitle(account)} · ${list.name}`}
          </span>
          <IconButton
            icon="more"
            label={t('list.more', { list: list.name })}
            onclick={(event) => openMenu(event, account, list)}
          />
        </h2>
        <form
          onsubmit={(event) => {
            event.preventDefault()
            void add(list.id)
          }}
        >
          <Icon name="add" />
          <input
            type="text"
            placeholder={t('tasks.add')}
            maxlength="1024"
            aria-label={t('tasks.addTo', { list: list.name })}
            bind:value={drafts[list.id]}
          />
        </form>
        <ul>
          {#each items.filter((task) => !task.completed) as task (task.id)}<TaskRow {task} />{/each}
        </ul>
        {#if done.length > 0}
          <details>
            <summary>{t('tasks.completed', { count: done.length })}</summary>
            <ul>
              {#each done as task (task.id)}<TaskRow {task} />{/each}
            </ul>
          </details>
        {/if}
      {/each}
      {#if account.tasks && lists.length === 0}
        <h2 class="panel-title">
          <span class="dot" style:background={account.color}></span>
          {accountTitle(account)}
        </h2>
        <button
          type="button"
          class="button text"
          onclick={() => (task = { kind: 'create', account, of: 'list' })}>{t('list.create')}</button
        >
      {/if}
      {#if lacksTasks(account)}
        <h2 class="panel-title">
          <span class="dot" style:background={account.color}></span>
          {accountTitle(account)}
        </h2>
        <p>{t('tasks.notAllowed')}</p>
        <button
          type="button"
          class="button text"
          onclick={() => (app.accountOpen = { account })}>{t('tasks.allow')}</button
        >
      {/if}
    {/each}
  </div>
</section>

{#if menu}<Menu {menu} onclose={() => (menu = undefined)} />{/if}
{#if task}<CollectionDialog {task} onclose={() => (task = undefined)} />{/if}

<style>
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  section {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  header {
    display: flex;
    align-items: center;
    height: 64px;
    padding: 0 12px 0 24px;
  }

  header:has(:global(button:first-child)) {
    padding-left: 8px;
  }

  h1 {
    flex: 1;
    font-weight: 500;
    font-size: 20px;
  }

  .lists {
    flex: 1;
    min-height: 0;
    padding: 0 12px 20px;
    overflow-y: auto;
  }

  p {
    padding: 0 14px 4px;
    color: var(--text-2);
    font-size: 13px;
  }

  form {
    display: flex;
    align-items: center;
    gap: 9px;
    padding-left: 9px;
    border-radius: 14px;
    color: var(--primary);
  }

  form:focus-within {
    background: var(--surface-3);
  }

  input {
    flex: 1;
    min-width: 0;
    height: 40px;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
  }

  input::placeholder {
    color: var(--primary);
  }

  summary {
    padding: 8px 12px;
    border-radius: 14px;
    color: var(--text-2);
    font-weight: 550;
    font-size: 13px;
    cursor: pointer;
  }

  @media (max-width: 720px) {
    input {
      height: 48px;
      font-size: 16px;
    }
  }
</style>
