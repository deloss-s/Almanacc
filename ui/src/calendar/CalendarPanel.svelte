<script lang="ts">
  import * as api from '../lib/api'
  import { app, attempt, accountTitle, calendarAccounts, reload } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import AccountGroup from '../shell/AccountGroup.svelte'
  import SidePanel from '../shell/SidePanel.svelte'
  import { calendar, edit, newEvent, refreshCalendar } from './calendar.svelte'
  import MiniMonth from './MiniMonth.svelte'

  const toggle = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setCalendarVisible(id, visible)
      await refreshCalendar()
    })

  /** Hides or shows all calendars of an account and keeps which of them are chosen. */
  const toggleAccount = (id: number, visible: boolean) =>
    attempt(async () => {
      await api.setCalendarsVisible(id, visible)
      await reload()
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
    <AccountGroup {account} bind:closed={app.prefs.closedInCalendar}>
      {#snippet end()}
        <input
          type="checkbox"
          role="switch"
          title={t('calendar.showAccount', { name: accountTitle(account) })}
          aria-label={t('calendar.showAccount', { name: accountTitle(account) })}
          checked={account.calendarsVisible}
          onchange={(event) => toggleAccount(account.id, event.currentTarget.checked)}
        />
      {/snippet}
    {#each calendar.calendars.filter((item) => item.accountId === account.id) as item (item.id)}
      <label class={['nav-item', { off: !account.calendarsVisible }]}>
        <input
          type="checkbox"
          class="checkbox"
          style:--color={item.color}
          checked={item.visible}
          disabled={!account.calendarsVisible}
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
    </AccountGroup>
  {/each}
</SidePanel>

<style>
  label {
    flex: none;
    height: 36px;
    cursor: pointer;
  }

  .off {
    cursor: default;
    opacity: 0.45;
  }

  .lock {
    color: var(--text-3);
  }
</style>
