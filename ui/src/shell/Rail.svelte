<script lang="ts">
  import { app, openSection, type Section } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { IconName } from '../lib/icons'
  import { t } from '../lib/i18n'
  import { unread } from '../mail/mail.svelte'
  import Mark from './Mark.svelte'

  const items: { id: Section; label: string; icon: IconName; active: IconName }[] = $derived([
    { id: 'mail', label: t('section.mail'), icon: 'mail', active: 'mailFill' },
    // Real accounts have only mail so far.
    ...(app.info?.demoMode
      ? [
          {
            id: 'calendar',
            label: t('section.calendar'),
            icon: 'calendar',
            active: 'calendarFill',
          } as const,
        ]
      : []),
    ...(app.narrow && app.info?.demoMode
      ? [{ id: 'tasks', label: t('section.tasks'), icon: 'tasks', active: 'tasksFill' } as const]
      : []),
  ])
  const current = $derived.by(() => {
    if (!app.info?.demoMode) return 'mail'
    return !app.narrow && app.prefs.section === 'tasks' ? 'calendar' : app.prefs.section
  })
</script>

<!-- A rail on a computer, the bottom bar on a phone. -->
{#if !app.narrow || items.length > 1}
<nav aria-label={t('section.all')}>
  {#if !app.narrow}<span class="mark"><Mark size={36} /></span>{/if}
  {#each items as item (item.id)}
    {const active = $derived(current === item.id)}
    <button
      type="button"
      aria-current={active ? 'page' : undefined}
      onclick={() => openSection(item.id)}
    >
      <span class="pill">
        <Icon name={active ? item.active : item.icon} />
        {#if item.id === 'mail' && unread('inbox') > 0}<span class="badge">{unread('inbox')}</span
          >{/if}
      </span>
      {item.label}
    </button>
  {/each}
  {#if !app.narrow}
    <button type="button" class="last" onclick={() => (app.settingsOpen = true)}>
      <span class="pill"><Icon name="settings" /></span>
      {t('settings.title')}
    </button>
  {/if}
</nav>
{/if}

<style>
  nav {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    width: 84px;
    padding: 16px 0 14px;
  }

  .mark {
    display: grid;
    margin-bottom: 14px;
  }

  button {
    display: grid;
    justify-items: center;
    gap: 4px;
    width: 72px;
    border-radius: 16px;
    color: var(--text-2);
    font-weight: 500;
    font-size: 12px;
  }

  button[aria-current] {
    color: var(--text);
    font-weight: 650;
  }

  .last {
    margin-top: auto;
  }

  .pill {
    position: relative;
    display: grid;
    place-items: center;
    width: 56px;
    height: 32px;
    border-radius: 16px;
    transition: background 0.15s;
  }

  button:hover .pill {
    background: var(--hover);
  }

  button[aria-current] .pill {
    background: var(--selected);
    color: var(--selected-text);
  }

  .badge {
    position: absolute;
    top: -2px;
    left: 32px;
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: var(--primary);
    color: var(--on-primary);
    font-weight: 650;
    font-size: 11px;
    line-height: 18px;
    text-align: center;
  }

  @media (max-width: 720px) {
    nav {
      flex-direction: row;
      justify-content: space-around;
      width: 100%;
      padding: 10px 8px calc(8px + var(--inset-bottom));
      background: var(--surface-3);
    }

    button {
      flex: 1;
      max-width: 120px;
    }
  }
</style>
