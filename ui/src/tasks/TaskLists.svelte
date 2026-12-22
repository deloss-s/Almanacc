<!-- Every task list as a card of its own. -->
<script lang="ts">
  import { lacks } from '../lib/accounts'
  import { account, accountTitle, app } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import TaskRow from './TaskRow.svelte'
  import { newTask, saveTask, tasks } from './tasks.svelte'

  /** Without `only`, all lists that are switched on. */
  let { only }: { only?: number } = $props()

  /** Text of the new task by list. */
  let drafts = $state<Record<number, string>>({})

  async function add(listId: number) {
    const title = drafts[listId]?.trim()
    if (title && (await saveTask(newTask(listId, title)))) drafts[listId] = ''
  }

  const cards = $derived(
    app.accounts.flatMap((owner) =>
      tasks.lists
        .filter((list) => list.accountId === owner.id && list.visible)
        .filter((list) => only === undefined || list.id === only)
        .map((list) => {
          const items = tasks.items.filter((task) => task.listId === list.id)
          return {
            list,
            open: items.filter((task) => !task.completed),
            done: items.filter((task) => task.completed),
          }
        }),
    ),
  )
  const toggle = (id: number) =>
    (app.prefs.closedLists = app.prefs.closedLists.includes(id)
      ? app.prefs.closedLists.filter((other) => other !== id)
      : [...app.prefs.closedLists, id])
  const allHidden = $derived(tasks.lists.length > 0 && !tasks.lists.some((list) => list.visible))
</script>

<div class="cards">
  {#if allHidden}<p class="hint">{t('tasks.allHidden')}</p>{/if}
  {#each cards as { list, open, done } (list.id)}
    {const owner = $derived(account(list.accountId))}
    {const closed = $derived(only === undefined && app.prefs.closedLists.includes(list.id))}
    <article style:--account={owner?.color} aria-label={list.name}>
      <h2>
        <button
          type="button"
          class="head"
          aria-expanded={!closed}
          disabled={only !== undefined}
          onclick={() => toggle(list.id)}
        >
          <span class="mark"><Icon name="tasks" size={20} /></span>
          <span class="names">
            <span class="name">{list.name}</span>
            {#if accountTitle(owner) !== list.name}
              <span class="account">{accountTitle(owner)}</span>
            {/if}
          </span>
          <span class="count" title={t('tasks.open', { count: open.length })}>{open.length}</span>
          {#if only === undefined}
            <span class={['arrow', { closed }]}><Icon name="down" size={20} /></span>
          {/if}
        </button>
      </h2>
      {#if !closed}
        <ul>
          {#each open as task (task.id)}<TaskRow {task} />{/each}
        </ul>
        {#if open.length === 0}<p class="nothing">{t('tasks.nothing')}</p>{/if}
        <form
          onsubmit={(event) => {
            event.preventDefault()
            void add(list.id)
          }}
        >
          <Icon name="add" size={20} />
          <input
            type="text"
            enterkeyhint="done"
            placeholder={t('tasks.add')}
            maxlength="1024"
            aria-label={t('tasks.addTo', { list: list.name })}
            bind:value={drafts[list.id]}
          />
        </form>
        {#if done.length > 0}
          <details>
            <summary>{t('tasks.completed', { count: done.length })}</summary>
            <ul>
              {#each done as task (task.id)}<TaskRow {task} />{/each}
            </ul>
          </details>
        {/if}
      {/if}
    </article>
  {/each}
  {#if only === undefined}
    {#each app.accounts as owner (owner.id)}
      {const empty = $derived(owner.tasks && !tasks.lists.some((list) => list.accountId === owner.id))}
      {#if empty || lacks(owner, 'tasks')}
        <article style:--account={owner.color}>
          <p class="hint">
            <strong>{accountTitle(owner)}</strong>
            {t(empty ? 'tasks.noLists' : 'tasks.notAllowed')}
          </p>
          <button
            type="button"
            class="button text"
            onclick={() => (app.accountOpen = { account: owner })}
            >{t(empty ? 'account.settings' : 'tasks.allow')}</button
          >
        </article>
      {/if}
    {/each}
  {/if}
</div>

<style>
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(300px, 100%), 1fr));
    align-items: start;
    gap: 14px;
  }

  /* A list on its own stands in the middle. */
  .cards:has(> article:only-child) {
    grid-template-columns: minmax(0, 720px);
    justify-content: center;
  }

  article {
    min-width: 0;
    padding: 6px;
    border: 1px solid var(--outline-variant);
    border-radius: 20px;
    background: var(--surface-2);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 52px;
    padding: 6px 8px;
    border-radius: 14px;
    text-align: start;
  }

  .head:hover:enabled {
    background: var(--hover);
  }

  .head:disabled {
    color: inherit;
    cursor: default;
    opacity: 1;
  }

  .mark {
    display: grid;
    flex: none;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--account) 20%, var(--surface-1));
    color: color-mix(in srgb, var(--account) 70%, var(--text));
  }

  .names {
    display: grid;
    flex: 1;
    min-width: 0;
  }

  .name,
  .account {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    font-weight: 650;
    font-size: 15px;
  }

  .account {
    color: var(--text-2);
    font-weight: 400;
    font-size: 12px;
  }

  .count {
    min-width: 26px;
    padding: 0 8px;
    border-radius: 13px;
    background: var(--surface-4);
    color: var(--text-2);
    font-weight: 600;
    font-size: 12px;
    line-height: 24px;
    text-align: center;
  }

  .arrow {
    display: grid;
    color: var(--text-2);
    transform: rotate(180deg);
    transition: transform 0.15s var(--ease);
  }

  .arrow.closed {
    transform: none;
  }

  .nothing,
  .hint {
    padding: 4px 12px 8px;
    color: var(--text-2);
    font-size: 13px;
  }

  .hint strong {
    display: block;
    color: var(--text);
  }

  form {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 6px 4px 4px;
    padding-left: 10px;
    border-radius: 14px;
    background: var(--surface-1);
    color: var(--text-2);
  }

  form:focus-within {
    color: var(--primary);
    box-shadow: inset 0 0 0 2px var(--primary);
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
    color: var(--text-2);
  }

  summary {
    padding: 8px 12px;
    border-radius: 14px;
    color: var(--text-2);
    font-weight: 550;
    font-size: 13px;
    cursor: pointer;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine), (pointer: coarse) {
    input {
      height: 48px;
      font-size: 16px;
    }
  }
</style>
