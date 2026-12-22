<script lang="ts">
  import { app, sections } from '../lib/app.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t, type MessageKey } from '../lib/i18n'

  const groups: { title: MessageKey; keys: [string, MessageKey][] }[] = [
    {
      title: 'keys.general',
      keys: [
        ['1', 'section.mail'],
        ['2', 'section.calendar'],
        ['3', 'section.tasks'],
        ['4', 'section.contacts'],
        ['5', 'settings.accounts'],
        ['/', 'keys.search'],
        ['[', 'panel.toggle'],
        [',', 'settings.title'],
        ['?', 'keys.title'],
      ],
    },
    {
      title: 'section.mail',
      keys: [
        ['C', 'mail.compose'],
        ['J  K', 'keys.nextPrevious'],
        ['X', 'action.select'],
        ['R  A  F', 'keys.answer'],
        ['E', 'action.archive'],
        ['Del', 'action.trash'],
        ['S', 'action.star'],
        ['U', 'keys.unread'],
        ['Esc', 'action.close'],
      ],
    },
    {
      title: 'section.calendar',
      keys: [
        ['N', 'calendar.new'],
        ['T', 'date.today'],
        ['←  →', 'keys.period'],
        ['D  W  M  A', 'keys.views'],
        ['K', 'section.tasks'],
      ],
    },
    { title: 'section.tasks', keys: [['N', 'tasks.new']] },
    {
      title: 'section.contacts',
      keys: [
        ['N', 'contacts.new'],
        ['J  K', 'keys.nextPrevious'],
        ['Esc', 'action.close'],
      ],
    },
  ]

  const available = $derived(sections())
  const shown = $derived(
    groups
      .filter(
        ({ title }) =>
          (title !== 'section.calendar' || available.calendar) &&
          (title !== 'section.tasks' || available.tasks) &&
          (title !== 'section.contacts' || available.contacts),
      )
      .map(({ title, keys }) => ({
        title,
        keys: keys.filter(
          ([, label]) =>
            (label !== 'section.calendar' || available.calendar) &&
            (label !== 'section.contacts' || available.contacts) &&
            (label !== 'section.tasks' || available.tasks),
        ),
      })),
  )
</script>

<Dialog label={t('keys.title')} width={760} onclose={() => (app.shortcutsOpen = false)}>
  <header>
    <h2>{t('keys.title')}</h2>
    <IconButton
      icon="close"
      label={t('action.close')}
      onclick={() => (app.shortcutsOpen = false)}
    />
  </header>
  <div class="groups">
    {#each shown as group (group.title)}
      <section>
        <h3>{t(group.title)}</h3>
        <dl>
          {#each group.keys as [keys, label] (keys)}
            <dt>{#each keys.split('  ') as one (one)}<kbd>{one}</kbd>{/each}</dt>
            <dd>{t(label)}</dd>
          {/each}
        </dl>
      </section>
    {/each}
  </div>
</Dialog>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 12px;
  }

  h2 {
    font-size: 22px;
  }

  h3 {
    margin-bottom: 10px;
    color: var(--primary);
    font-weight: 600;
  }

  .groups {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: 24px;
  }

  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 12px;
    align-items: center;
    margin: 0;
  }

  dt {
    display: flex;
    gap: 4px;
  }

  dd {
    margin: 0;
    color: var(--text-2);
  }

  kbd {
    min-width: 26px;
    padding: 2px 7px;
    border-radius: 7px;
    background: var(--surface-4);
    font: inherit;
    font-weight: 600;
    font-size: 12px;
    text-align: center;
  }
</style>
