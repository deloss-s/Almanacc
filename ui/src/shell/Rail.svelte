<script lang="ts">
  import { app, currentSection, openSection, sections, type Section, tasksApart } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { IconName } from '../lib/icons'
  import { t, type MessageKey } from '../lib/i18n'
  import { edit, newEvent } from '../calendar/calendar.svelte'
  import { editContact, newContact } from '../contacts/contacts.svelte'
  import { compose, mail, unread } from '../mail/mail.svelte'
  import Mark from './Mark.svelte'

  interface Item {
    id: Section
    label: string
    icon: IconName
    active: IconName
  }

  const items = $derived.by(() => {
    const available = sections()
    const all: Item[] = [
      { id: 'mail', label: t('section.mail'), icon: 'mail', active: 'mailFill' },
      { id: 'calendar', label: t('section.calendar'), icon: 'calendar', active: 'calendarFill' },
      { id: 'contacts', label: t('section.contacts'), icon: 'contacts', active: 'contactsFill' },
      { id: 'tasks', label: t('section.tasks'), icon: 'tasks', active: 'tasksFill' },
    ]
    return all.filter(({ id }) => id !== 'accounts' && available[id] && (id !== 'tasks' || tasksApart()))
  })
  const accounts: Item = $derived({
    id: 'accounts',
    label: t('settings.accounts'),
    icon: 'people',
    active: 'people',
  })
  const current = $derived(currentSection())
  /** With a drawer, the main button of a section would be out of sight. */
  const create = $derived(
    (
      {
        mail: { label: 'mail.compose', icon: 'edit', run: compose },
        calendar: { label: 'calendar.new', icon: 'add', run: () => edit(newEvent()) },
        contacts: { label: 'contacts.new', icon: 'add', run: () => editContact(newContact()) },
      } as Partial<Record<Section, { label: MessageKey; icon: IconName; run: () => unknown }>>
    )[current],
  )
</script>

{#snippet entry(item: Item)}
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
{/snippet}

<!-- A rail on a computer, the bottom bar on a phone, where an open message needs the space. -->
{#if !app.narrow || (items.length > 1 && !(current === 'mail' && mail.open))}
<nav aria-label={t('section.all')}>
  {#if !app.narrow && app.touch && create}
    <button type="button" class="create" aria-label={t(create.label)} onclick={create.run}>
      <Icon name={create.icon} />
    </button>
  {:else if !app.narrow}
    <span class="mark"><Mark size={36} /></span>
  {/if}
  {#each items as item (item.id)}{@render entry(item)}{/each}
  {#if !app.narrow}
    <span class="space"></span>
    {@render entry(accounts)}
    <button type="button" onclick={() => (app.settingsOpen = true)}>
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
    gap: 10px;
    width: 78px;
    padding: 12px 0 10px;
    overflow-y: auto;
    scrollbar-width: none;
  }

  .create {
    flex: none;
    place-items: center;
    width: 56px;
    height: 56px;
    margin-bottom: 10px;
    background: var(--primary-container);
    color: var(--on-primary-container);
  }

  .mark {
    display: grid;
    margin-bottom: 10px;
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

  .space {
    flex: 1;
  }

  .pill {
    position: relative;
    display: grid;
    place-items: center;
    width: 56px;
    height: 30px;
    border-radius: 15px;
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

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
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
