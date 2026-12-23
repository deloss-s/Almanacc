<script lang="ts">
  import { app, listWidth, openMenu } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import { dim } from '../lib/motion'
  import Resizer from '../lib/Resizer.svelte'
  import SearchBar from '../shell/SearchBar.svelte'
  import SyncButton from '../shell/SyncButton.svelte'
  import Avatar from './Avatar.svelte'
  import { contactMenu, contacts, editContact, newContact, shownContacts } from './contacts.svelte'
  import ContactsPanel from './ContactsPanel.svelte'
  import ContactView from './ContactView.svelte'
  import { labelName } from './labels'
  import { numberLink, titleOf } from './people'

  const groups = $derived(shownContacts())
  const count = $derived(groups.reduce((sum, group) => sum + group.contacts.length, 0))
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

  let scroller = $state<HTMLElement>()
  let letters = $state<HTMLElement>()
  /** The letter under the finger. */
  let letter = $state<string>()

  function goTo(event: PointerEvent) {
    const box = letters?.getBoundingClientRect()
    if (!box) return
    const index = Math.floor(((event.clientY - box.top) / box.height) * groups.length)
    const next = groups[Math.max(0, Math.min(groups.length - 1, index))]?.letter
    if (!next || next === letter) return
    letter = next
    navigator.vibrate?.(5)
    scroller?.querySelector(`[data-letter="${CSS.escape(next)}"] + ul`)?.scrollIntoView({ block: 'start' })
  }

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
      <header>
        <h1>{contacts.lists.find((list) => list.id === contacts.only)?.name ?? t('contacts.all')}</h1>
        <span class="count">{count}</span>
      </header>
      <div class="scroll" bind:this={scroller}>
        {#each groups as group (group.letter)}
          <h2 data-letter={group.letter}><span>{group.letter}</span></h2>
          <ul>
            {#each group.contacts as contact (contact.id)}
              {const title = $derived(titleOf(contact) || t('contacts.noName'))}
              {const phone = $derived(contact.phones[0])}
              <li class={{ current: contact.id === contacts.open }}>
                <button
                  type="button"
                  class="open"
                  aria-current={contact.id === contacts.open ? 'true' : undefined}
                  onclick={() => (contacts.open = contact.id ?? undefined)}
                  oncontextmenu={(click) => openMenu(click, contactMenu(contact))}
                >
                  <Avatar {contact} />
                  <span class="text">
                    <span class="line">
                      <span class="name">{title}</span>
                      {#if contact.company && contact.company !== title}
                        <span class="company">{contact.company}</span>
                      {/if}
                    </span>
                    <span class="line detail">
                      {#if phone}
                        <span class="number">{phone.value}</span>
                        {#if labelName(phone.label)}<span class="kind">{labelName(phone.label)}</span>{/if}
                        {#if contact.phones.length > 1}
                          <span class="kind" title={t('contacts.more', { count: contact.phones.length - 1 })}
                            >+{contact.phones.length - 1}</span
                          >
                        {/if}
                      {:else}
                        <span class="none">{t('contacts.noNumber')}</span>
                      {/if}
                    </span>
                  </span>
                </button>
                {#if phone}
                  <a
                    class="call"
                    href={numberLink('tel', phone.value)}
                    target="_blank"
                    rel="noopener noreferrer"
                    aria-label={t('contacts.callTo', { name: title })}
                    title={t('contacts.callTo', { name: title })}><Icon name="phone" size={20} /></a
                  >
                {/if}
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
      </div>
      {#if groups.length > 5}
        <!-- The search and the arrow keys do the same for the keyboard. -->
        <div
          class="letters"
          role="presentation"
          title={t('contacts.letters')}
          bind:this={letters}
          onpointerdown={(event) => {
            event.currentTarget.setPointerCapture(event.pointerId)
            goTo(event)
          }}
          onpointermove={(event) => event.buttons > 0 && goTo(event)}
          onpointerup={() => (letter = undefined)}
          onpointercancel={() => (letter = undefined)}
        >
          {#each groups as group (group.letter)}
            <span class={{ on: group.letter === letter }}>{group.letter}</span>
          {/each}
        </div>
        {#if letter}<div class="bubble" transition:dim aria-hidden="true">{letter}</div>{/if}
      {/if}
    </section>
    {#if !app.medium}
      <Resizer label={t('panel.resize')} bind:value={app.prefs.listWidth} min={320} max={640} />
    {/if}
    {#if open}
      <div class={['reading', { covers: app.medium }]}><ContactView contact={open} /></div>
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
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    min-width: 0;
  }

  .people.hidden {
    display: none;
  }

  .scroll {
    flex: 1;
    min-height: 0;
    padding: 0 12px 12px;
    overflow-y: auto;
  }

  .reading {
    flex: 1;
    min-width: 0;
  }

  header {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    height: 54px;
    padding: 0 20px;
  }

  h1 {
    overflow: hidden;
    font-weight: 500;
    font-size: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    flex: none;
    padding: 2px 10px;
    border-radius: 12px;
    background: var(--primary-container);
    color: var(--on-primary-container);
    font-weight: 600;
    font-size: 12px;
  }

  h2 {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 6px 4px;
    background: var(--surface-1);
    color: var(--primary);
    font-weight: 700;
    font-size: 14px;
  }

  h2 span {
    display: inline-block;
    min-width: 40px;
    text-align: center;
  }

  /* The people under one letter are one block. */
  ul {
    display: grid;
    gap: 2px;
    margin-bottom: 6px;
    overflow: hidden;
    border-radius: 20px;
    scroll-margin-top: 34px;
  }

  /* Thousands of rows cost nothing while they are out of sight. */
  li {
    display: flex;
    align-items: center;
    min-width: 0;
    border-radius: 6px;
    background: var(--surface-2);
    content-visibility: auto;
    contain-intrinsic-size: auto 68px;
    transition: background 0.15s;
  }

  li:hover {
    background: var(--surface-3);
  }

  li.current {
    background: var(--selected);
    color: var(--selected-text);
  }

  .open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 14px;
    min-width: 0;
    height: 68px;
    padding: 0 12px;
    border-radius: inherit;
    text-align: start;
  }

  .open:focus-visible {
    outline-offset: -2px;
  }

  .text {
    display: grid;
    flex: 1;
    gap: 1px;
    min-width: 0;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .name,
  .company,
  .number,
  .none {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    font-weight: 600;
    font-size: 15px;
  }

  .company {
    flex: 0 9999 auto;
    min-width: 0;
    color: var(--text-3);
    font-size: 12px;
  }

  .detail {
    color: var(--text-2);
    font-size: 13px;
  }

  .number {
    font-variant-numeric: tabular-nums;
  }

  .none {
    color: var(--text-3);
  }

  .kind {
    flex: none;
    padding: 0 7px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--text) 8%, transparent);
    font-size: 11px;
  }

  .current :is(.detail, .company, .none) {
    color: inherit;
  }

  .call {
    display: grid;
    flex: none;
    place-items: center;
    width: 40px;
    height: 40px;
    margin-right: 12px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--primary) 12%, transparent);
    color: var(--primary);
    transition: transform 0.15s var(--ease);
  }

  .call:active {
    transform: scale(0.9);
  }

  .letters {
    position: absolute;
    top: 62px;
    right: 0;
    bottom: 12px;
    z-index: 2;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    width: 22px;
    max-height: 560px;
    margin: auto 0;
    color: var(--text-3);
    font-weight: 600;
    font-size: 10px;
    line-height: 1;
    cursor: pointer;
    touch-action: none;
  }

  .letters span {
    display: grid;
    flex: 0 1 18px;
    place-items: center;
    min-height: 0;
  }

  .letters .on {
    color: var(--primary);
  }

  .people:has(.letters) .scroll {
    padding-right: 24px;
    scrollbar-width: none;
  }

  .bubble {
    position: absolute;
    top: 50%;
    right: 40px;
    z-index: 3;
    display: grid;
    place-items: center;
    width: 72px;
    height: 72px;
    margin-top: -36px;
    border-radius: 36px 36px 8px;
    background: var(--primary);
    color: var(--on-primary);
    font-weight: 600;
    font-size: 30px;
    pointer-events: none;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .scroll {
      /* Room for the button above the last row. */
      padding-bottom: 88px;
    }

    .letters {
      bottom: 88px;
    }
  }
</style>
