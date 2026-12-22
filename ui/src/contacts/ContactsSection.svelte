<script lang="ts">
  import { account, app, listWidth, openMenu } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import Resizer from '../lib/Resizer.svelte'
  import SearchBar from '../shell/SearchBar.svelte'
  import SyncButton from '../shell/SyncButton.svelte'
  import { contactMenu, contacts, editContact, newContact, shownContacts } from './contacts.svelte'
  import ContactsPanel from './ContactsPanel.svelte'
  import ContactView from './ContactView.svelte'
  import { titleOf } from './people'

  const groups = $derived(shownContacts())
  const open = $derived(contacts.items.find((item) => item.id === contacts.open))
  /** A contact takes the whole width when it does not fit beside the list. */
  const reading = $derived(app.medium && open !== undefined)
  const allHidden = $derived(
    contacts.lists.length > 0 && !contacts.lists.some((list) => list.visible),
  )

  backCloses(
    () => contacts.open !== undefined,
    () => (contacts.open = undefined),
  )

  // The keyboard can open a contact that is out of sight.
  $effect(() => {
    if (contacts.open !== undefined)
      document.querySelector('.people [aria-current]')?.scrollIntoView({ block: 'nearest' })
  })
</script>

<ContactsPanel />
<main class="section">
  {#if !(app.narrow && reading)}
    <div class="topbar">
      <SearchBar
        label={t('contacts.search')}
        value={contacts.query}
        oninput={(text) => (contacts.query = text)}
      />
      <SyncButton />
    </div>
  {/if}
  <div class="content">
    <!-- The list stays in the page while a contact covers it, so that its position is kept. -->
    <section
      class={['surface people', { hidden: reading }]}
      aria-label={t('section.contacts')}
      style:width={listWidth()}
    >
      {#each groups as group (group.letter)}
        <h2>{group.letter}</h2>
        <ul>
          {#each group.contacts as contact (contact.id)}
            {const title = $derived(titleOf(contact) || t('contacts.noName'))}
            {const detail = $derived(
              [contact.company, contact.emails[0]?.value, contact.phones[0]?.value].find(
                (text) => text && text !== title,
              ),
            )}
            <li>
              <button
                type="button"
                aria-current={contact.id === contacts.open ? 'true' : undefined}
                onclick={() => (contacts.open = contact.id ?? undefined)}
                oncontextmenu={(click) => openMenu(click, contactMenu(contact))}
              >
                <span class="initial" style:--account={account(contact.accountId)?.color}>
                  {title.charAt(0).toUpperCase()}
                </span>
                <span class="text">
                  <span class="name">{title}</span>
                  {#if detail}<span class="detail">{detail}</span>{/if}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="empty">
          {t(
            allHidden
              ? 'contacts.allHidden'
              : contacts.query.trim()
                ? 'contacts.notFound'
                : 'contacts.empty',
          )}
        </p>
      {/each}
    </section>
    {#if !app.medium}
      <Resizer label={t('panel.resize')} bind:value={app.prefs.listWidth} min={320} max={640} />
    {/if}
    {#if open}
      <div class="reading"><ContactView contact={open} /></div>
    {:else if !app.medium}
      <div class="surface reading"><p class="empty">{t('contacts.select')}</p></div>
    {/if}
  </div>
  {#if app.narrow && !open}
    <button type="button" class="new-button floating" onclick={() => editContact(newContact())}>
      <Icon name="add" />
      {t('contacts.new')}
    </button>
  {/if}
</main>

<style>
  .people {
    flex: none;
    min-width: 0;
    padding: 8px;
    overflow-y: auto;
  }

  .hidden {
    display: none;
  }

  .reading {
    flex: 1;
    min-width: 0;
  }

  h2 {
    padding: 10px 14px 4px;
    color: var(--text-2);
    font-weight: 600;
    font-size: 13px;
  }

  /* Thousands of rows cost nothing while they are out of sight. */
  li {
    content-visibility: auto;
    contain-intrinsic-size: auto 56px;
  }

  button {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    height: 56px;
    padding: 0 12px;
    border-radius: 16px;
    text-align: start;
  }

  button:hover {
    background: var(--hover);
  }

  button[aria-current] {
    background: var(--selected);
    color: var(--selected-text);
  }

  .new-button {
    width: auto;
  }

  .initial {
    display: grid;
    flex: none;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--account) 20%, var(--surface-1));
    color: color-mix(in srgb, var(--account) 70%, var(--text));
    font-weight: 600;
  }

  .text {
    display: grid;
    min-width: 0;
  }

  .name {
    font-weight: 550;
  }

  .name,
  .detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail {
    opacity: 0.75;
    font-size: 13px;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .people {
      /* Room for the button above the last row. */
      padding-bottom: 88px;
    }
  }
</style>
