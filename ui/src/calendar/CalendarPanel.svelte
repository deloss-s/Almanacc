<script lang="ts">
  import * as api from '../lib/api'
  import { app, attempt, calendarAccounts, problemText } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import SidePanel from '../shell/SidePanel.svelte'
  import { calendar, edit, newEvent, refreshCalendar } from './calendar.svelte'
  import MiniMonth from './MiniMonth.svelte'

  const toggle = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setCalendarVisible(id, visible)
      await refreshCalendar()
    })
</script>

<SidePanel label={t('calendar.calendars')}>
  {#if !app.narrow}
    <button type="button" class="new-button" onclick={() => edit(newEvent())}>
      <Icon name="add" />
      {t('calendar.new')}
    </button>
  {/if}
  <MiniMonth />
  {#each calendarAccounts() as account (account.id)}
    <h2 class="panel-title" title={account.address}>{account.name}</h2>
    {#if account.problem}
      <button type="button" class="problem" onclick={() => (app.accountOpen = { account })}>
        <Icon name="warning" size={16} />{problemText(account.problem, account.kind)}
      </button>
    {/if}
    {#each calendar.calendars.filter((item) => item.accountId === account.id) as item (item.id)}
      <label class="nav-item">
        <input
          type="checkbox"
          class="checkbox"
          style:--color={item.color}
          checked={item.visible}
          onchange={(event) => toggle(item.id, event.currentTarget.checked)}
        />
        <span class="label">{item.name}</span>
        {#if item.readOnly}
          <span class="lock" role="img" aria-label={t('calendar.readOnly')} title={t('calendar.readOnly')}>
            <Icon name="lock" size={16} />
          </span>
        {/if}
      </label>
    {/each}
  {/each}
</SidePanel>

<style>
  h2 {
    margin-top: 12px;
  }

  label {
    flex: none;
    height: 36px;
    cursor: pointer;
  }

  .problem {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 16px 6px;
    color: var(--danger);
    font-size: 12px;
    text-align: start;
  }

  .lock {
    color: var(--text-3);
  }
</style>
