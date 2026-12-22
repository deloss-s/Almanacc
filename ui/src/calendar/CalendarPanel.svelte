<script lang="ts">
  import * as api from '../lib/api'
  import { app, attempt } from '../lib/app.svelte'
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
  {#each app.accounts as account (account.id)}
    <h2 class="panel-title" title={account.address}>{account.name}</h2>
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


  .lock {
    color: var(--text-3);
  }
</style>
