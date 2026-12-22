<script lang="ts">
  import * as api from '../lib/api'
  import { app, attempt, reload, type SwipeAction } from '../lib/app.svelte'
  import { fromSeconds } from '../lib/dates'
  import Dialog from '../lib/Dialog.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { formatDate, t } from '../lib/i18n'
  import { SWIPES } from '../mail/actions'

  const UNDO_SECONDS = [0, 5, 10, 20, 30]
  const swipes = Object.keys(SWIPES) as SwipeAction[]
  const close = () => (app.settingsOpen = false)

  let runs = $state<api.SyncRun[]>([])
  $effect(() => {
    void attempt(async () => (runs = await api.syncRuns(5)))
  })

  const leaveDemo = () =>
    attempt(async () => {
      await api.setDemoMode(false)
      close()
      await reload()
    })
</script>

{#snippet choice(
  label: string,
  value: string,
  options: { value: string; label: string }[],
  select: (value: string) => void,
)}
  <div class="row">
    <span>{label}</span>
    <div class="segments" role="group" aria-label={label}>
      {#each options as option (option.value)}
        <button
          type="button"
          aria-pressed={value === option.value}
          onclick={() => select(option.value)}>{option.label}</button
        >
      {/each}
    </div>
  </div>
{/snippet}

<Dialog label={t('settings.title')} width={620} onclose={close}>
  <header>
    <h2>{t('settings.title')}</h2>
    <IconButton icon="close" label={t('action.close')} onclick={close} />
  </header>

  <section>
    <h3>{t('settings.appearance')}</h3>
    {@render choice(
      t('settings.theme'),
      app.prefs.theme,
      [
        { value: 'system', label: t('settings.system') },
        { value: 'light', label: t('settings.light') },
        { value: 'dark', label: t('settings.dark') },
      ],
      (value) => (app.prefs.theme = value as typeof app.prefs.theme),
    )}
    {@render choice(
      t('settings.density'),
      app.prefs.density,
      [
        { value: 'comfortable', label: t('settings.comfortable') },
        { value: 'compact', label: t('settings.compact') },
      ],
      (value) => (app.prefs.density = value as typeof app.prefs.density),
    )}
  </section>

  <section>
    <h3>{t('section.mail')}</h3>
    <label class="row">
      <span>{t('settings.undoSend')}</span>
      <select bind:value={app.prefs.undoSendSeconds}>
        {#each UNDO_SECONDS as seconds (seconds)}
          <option value={seconds}>
            {seconds ? t('settings.seconds', { count: seconds }) : t('settings.off')}
          </option>
        {/each}
      </select>
    </label>
    {#if app.narrow}
      <label class="row">
        <span>{t('settings.swipeRight')}</span>
        <select bind:value={app.prefs.swipeRight}>
          {#each swipes as swipe (swipe)}
            <option value={swipe}>{t(SWIPES[swipe].label)}</option>
          {/each}
        </select>
      </label>
      <label class="row">
        <span>{t('settings.swipeLeft')}</span>
        <select bind:value={app.prefs.swipeLeft}>
          {#each swipes as swipe (swipe)}
            <option value={swipe}>{t(SWIPES[swipe].label)}</option>
          {/each}
        </select>
      </label>
    {/if}
    {#each app.accounts as account (account.id)}
      <label class="field">
        {t('settings.signature', { address: account.address })}
        <textarea rows="2" bind:value={app.prefs.signatures[account.address]}></textarea>
      </label>
    {/each}
  </section>

  <section>
    <h3>{t('section.calendar')}</h3>
    <label class="row">
      <span>{t('settings.tasksInCalendar')}</span>
      <input type="checkbox" role="switch" bind:checked={app.prefs.tasksInCalendar} />
    </label>
  </section>

  <section>
    <h3>{t('settings.accounts')}</h3>
    {#each app.accounts as account (account.id)}
      <div class="row">
        <span class="account">
          <span class="dot" style:background={account.color}></span>
          {account.name} <small>{account.address}</small>
        </span>
      </div>
    {/each}
    <div class="row">
      <span>{t('settings.demo')}</span>
      <button type="button" class="button text" onclick={leaveDemo}>{t('demo.leave')}</button>
    </div>
  </section>

  <section>
    <h3>{t('runs.title')}</h3>
    <ul>
      {#each runs as run (run.id)}
        <li>
          {formatDate(fromSeconds(run.startedAt))} · {t(
            run.trigger === 'app' ? 'runs.app' : 'runs.background',
          )}{run.uiStarted ? '' : `, ${t('runs.noUi')}`} · {run.error ??
            t('runs.added', { count: run.newMessages })}
        </li>
      {/each}
    </ul>
  </section>

  <footer>
    {app.info?.name}
    {app.info?.version}
    {#if !app.narrow}
      <button
        type="button"
        class="button text"
        onclick={() => {
          close()
          app.shortcutsOpen = true
        }}>{t('keys.title')}</button
      >
    {/if}
  </footer>
</Dialog>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h2 {
    font-size: 24px;
  }

  h3 {
    margin-bottom: 4px;
    color: var(--primary);
    font-weight: 600;
  }

  section {
    padding-top: 20px;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 16px;
    min-height: 48px;
  }

  .field {
    margin-top: 8px;
  }

  .account {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  small,
  ul {
    color: var(--text-2);
    font-size: 13px;
  }

  select {
    height: 36px;
    padding: 0 10px;
    border: 1px solid var(--outline);
    border-radius: 10px;
    background: var(--surface-raised);
  }

  .segments {
    display: flex;
    padding: 3px;
    border-radius: 20px;
    background: var(--surface-4);
  }

  .segments button {
    height: 32px;
    padding: 0 14px;
    border-radius: 16px;
    color: var(--text-2);
    font-weight: 500;
    font-size: 13px;
  }

  .segments button[aria-pressed='true'] {
    background: var(--surface-1);
    color: var(--text);
    font-weight: 650;
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.2);
  }

  [role='switch'] {
    position: relative;
    width: 48px;
    height: 28px;
    margin: 0;
    border: 2px solid var(--outline);
    border-radius: 14px;
    appearance: none;
    cursor: pointer;
    transition: background 0.15s;
  }

  [role='switch']::after {
    content: '';
    position: absolute;
    inset: 4px auto 4px 4px;
    width: 16px;
    border-radius: 50%;
    background: var(--text-2);
    transition: transform 0.15s var(--ease);
  }

  [role='switch']:checked {
    border-color: var(--primary);
    background: var(--primary);
  }

  [role='switch']:checked::after {
    background: var(--on-primary);
    transform: translateX(20px);
  }

  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 16px;
    color: var(--text-3);
  }
</style>
