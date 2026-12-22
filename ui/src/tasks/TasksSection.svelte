<script lang="ts">
  import { app, hasDrawer } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import ManageButton from '../shell/ManageButton.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import TaskLists from './TaskLists.svelte'
  import { createTask, tasks } from './tasks.svelte'

  const visible = $derived(tasks.lists.filter((list) => list.visible))
  /** The list on the screen. It may have been hidden or deleted in the meantime. */
  const only = $derived(visible.find((list) => list.id === tasks.only))
  const count = (listId?: number) =>
    tasks.items.filter(
      (task) =>
        !task.completed &&
        (listId === undefined
          ? visible.some((list) => list.id === task.listId)
          : task.listId === listId),
    ).length

  function show(listId?: number) {
    tasks.only = listId
    app.drawerOpen = false
  }

  function togglePanel() {
    if (hasDrawer()) app.drawerOpen = true
    else app.prefs.panelOpen = !app.prefs.panelOpen
  }
</script>

<SidePanel label={t('section.tasks')}>
  {#if !hasDrawer()}
    <button type="button" class="new-button" onclick={() => createTask()}>
      <Icon name="add" />
      {t('tasks.new')}
    </button>
  {/if}
  <nav aria-label={t('section.tasks')}>
    <button
      type="button"
      class="nav-item"
      aria-current={only ? undefined : 'true'}
      onclick={() => show()}
    >
      <Icon name="tasks" size={20} />
      <span class="label">{t('tasks.all')}</span>
      <span class="count">{count() || ''}</span>
    </button>
    {#each app.accounts.filter( (item) => visible.some((list) => list.accountId === item.id), ) as account (account.id)}
      <AccountGroup {account} bind:closed={app.prefs.closedInTasks}>
        {#each visible.filter((list) => list.accountId === account.id) as list (list.id)}
          <button
            type="button"
            class="nav-item"
            aria-current={only?.id === list.id ? 'true' : undefined}
            onclick={() => show(list.id)}
          >
            <Icon name="list" size={20} />
            <span class="label">{list.name}</span>
            <span class="count">{count(list.id) || ''}</span>
          </button>
        {/each}
      </AccountGroup>
    {/each}
  </nav>
  <ManageButton />
</SidePanel>
<main class="section">
  <div class="topbar">
    <IconButton icon="menu" label={t('panel.toggle')} onclick={togglePanel} />
    <h1>{only?.name ?? t('section.tasks')}</h1>
  </div>
  <div class={['surface page', { single: only }]}><TaskLists only={only?.id} /></div>
  {#if app.narrow}
    <button type="button" class="new-button floating" onclick={() => createTask()}>
      <Icon name="add" />
      {t('tasks.new')}
    </button>
  {/if}
</main>

<style>
  nav {
    margin-top: 16px;
  }

  h1 {
    overflow: hidden;
    font-weight: 500;
    font-size: 22px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .page {
    flex: 1;
    min-height: 0;
    padding: 16px;
    overflow-y: auto;
  }

  .single > :global(*) {
    max-width: 720px;
    margin: 0 auto;
  }

  .new-button {
    flex: none;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .page {
      /* Room for the button above the last card. */
      padding: 14px 12px 92px;
    }
  }
</style>
