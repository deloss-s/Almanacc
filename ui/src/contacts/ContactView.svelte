<script lang="ts">
  import type { Contact } from '../lib/api'
  import { account, accountTitle, app, attempt, mailAccounts, showSnackbar } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import Sortable from '../lib/Sortable.svelte'
  import { composeTo } from '../mail/mail.svelte'
  import Avatar from './Avatar.svelte'
  import { birthdayHint, birthdayText } from './birthday'
  import { contacts, editContact, removeContact, reorder } from './contacts.svelte'
  import { labelName } from './labels'
  import { colorFor, numberLink, titleOf } from './people'

  let { contact }: { contact: Contact } = $props()

  const title = $derived(titleOf(contact) || t('contacts.noName'))
  const lists = $derived(contacts.lists.filter((list) => contact.lists.includes(list.id)))
  const readOnly = $derived(lists.some((list) => list.readOnly))
  const work = $derived([contact.jobTitle, contact.company].filter(Boolean).join(', '))
  const phone = $derived(contact.phones[0]?.value)
  const email = $derived(contact.emails[0]?.value)
  const canWrite = $derived(mailAccounts().length > 0)

  const copy = (text: string) =>
    attempt(async () => {
      await navigator.clipboard.writeText(text)
      showSnackbar({ text: t('contacts.copied', { text }) }, 3)
    })
</script>

{#snippet kind(label: string, index: number, count: number)}
  <span class="kind">
    {labelName(label)}
    {#if index === 0 && count > 1}<b>{t('contacts.main')}</b>{/if}
  </span>
{/snippet}

<article class="surface" aria-label={title} style:--person={colorFor(contact)}>
  <div class="banner">
    <header>
      {#if app.medium}
        <IconButton
          icon="back"
          label={t('contacts.back')}
          onclick={() => (contacts.open = undefined)}
        />
      {/if}
      <span class="space"></span>
      {#if !readOnly}
        <IconButton icon="edit" label={t('contacts.edit')} onclick={() => editContact(contact)} />
        <IconButton icon="trash" label={t('action.delete')} onclick={() => removeContact(contact)} />
      {/if}
    </header>
  </div>
  <div class="person">
    <span class="ring"><Avatar {contact} size={104} /></span>
    <h1>{title}</h1>
    {#if work && work !== title}<p>{work}</p>{/if}
    <div class="actions">
      {#if phone}
        <a href={numberLink('tel', phone)} target="_blank" rel="noopener noreferrer">
          <Icon name="phone" />{t('contacts.call')}
        </a>
        <a href={numberLink('sms', phone)} target="_blank" rel="noopener noreferrer">
          <Icon name="chat" />{t('contacts.message')}
        </a>
      {/if}
      {#if email && canWrite}
        <button type="button" onclick={() => composeTo(email)}>
          <Icon name="mail" />{t('contacts.mail')}
        </button>
      {/if}
    </div>
  </div>

  <div class="cards">
    {#if contact.phones.length > 0}
      <section>
        <h2><Icon name="phone" size={18} />{t('contacts.phones')}</h2>
        <Sortable
          items={contact.phones}
          name={(item) => item.value}
          fixed={readOnly}
          onmove={(from, to) => void reorder(contact, 'phones', from, to)}
        >
          {#snippet row(item, index)}
            <div class="item">
              <span class="value">
                <a href={numberLink('tel', item.value)} target="_blank" rel="noopener noreferrer"
                  >{item.value}</a
                >
                {@render kind(item.label, index, contact.phones.length)}
              </span>
              <a
                class="icon-button"
                href={numberLink('sms', item.value)}
                target="_blank"
                rel="noopener noreferrer"
                aria-label={t('contacts.messageTo', { number: item.value })}
                title={t('contacts.messageTo', { number: item.value })}><Icon name="chat" size={20} /></a
              >
              <IconButton
                icon="copy"
                size={20}
                label={t('contacts.copy', { text: item.value })}
                onclick={() => copy(item.value)}
              />
            </div>
          {/snippet}
        </Sortable>
      </section>
    {/if}
    {#if contact.emails.length > 0}
      <section>
        <h2><Icon name="mail" size={18} />{t('contacts.emails')}</h2>
        <Sortable
          items={contact.emails}
          name={(item) => item.value}
          fixed={readOnly}
          onmove={(from, to) => void reorder(contact, 'emails', from, to)}
        >
          {#snippet row(item, index)}
            <div class="item">
              <span class="value">
                <span>{item.value}</span>
                {@render kind(item.label, index, contact.emails.length)}
              </span>
              {#if canWrite}
                <IconButton
                  icon="send"
                  size={20}
                  label={t('contacts.write', { address: item.value })}
                  onclick={() => composeTo(item.value)}
                />
              {/if}
              <IconButton
                icon="copy"
                size={20}
                label={t('contacts.copy', { text: item.value })}
                onclick={() => copy(item.value)}
              />
            </div>
          {/snippet}
        </Sortable>
      </section>
    {/if}
    {#if contact.addresses.length > 0}
      <section>
        <h2><Icon name="place" size={18} />{t('contacts.addresses')}</h2>
        {#each contact.addresses as item, index (index)}
          {const text = $derived(
            [item.street, [item.postalCode, item.city].filter(Boolean).join(' '), item.region, item.country]
              .filter(Boolean)
              .join('\n'),
          )}
          <div class="item">
            <span class="value"><span>{text}</span>{@render kind(item.label, index, 1)}</span>
            <IconButton
              icon="copy"
              size={20}
              label={t('contacts.copy', { text })}
              onclick={() => copy(text)}
            />
          </div>
        {/each}
      </section>
    {/if}
    <section>
      <h2><Icon name="contacts" size={18} />{t('contacts.about')}</h2>
      {#if contact.birthday}
        <div class="item">
          <span class="value">
            <span>{birthdayText(contact.birthday)}</span>
            <span class="kind">{t('contacts.birthday')}</span>
          </span>
          <span class="soon">{birthdayHint(contact.birthday)}</span>
        </div>
      {/if}
      {#if contact.notes}
        <div class="item">
          <span class="value">
            <span>{contact.notes}</span>
            <span class="kind">{t('contacts.notes')}</span>
          </span>
        </div>
      {/if}
      <div class="item">
        <span class="value">
          <span class="lists">
            {#each lists as list (list.id)}<span>{list.name}</span>{/each}
          </span>
          <span class="kind">{accountTitle(account(contact.accountId))}</span>
        </span>
      </div>
    </section>
  </div>
</article>

<style>
  article {
    height: 100%;
    overflow-y: auto;
    container-type: inline-size;
  }

  .banner {
    height: 132px;
    padding: 0 12px;
    background:
      radial-gradient(
        circle at 85% -20%,
        color-mix(in srgb, var(--person) 55%, transparent),
        transparent 60%
      ),
      linear-gradient(
        120deg,
        color-mix(in srgb, var(--person) 34%, var(--surface-1)),
        color-mix(in srgb, var(--person) 12%, var(--surface-1))
      );
  }

  header {
    display: flex;
    align-items: center;
    height: 60px;
  }

  .space {
    flex: 1;
  }

  .person {
    display: grid;
    justify-items: center;
    margin-top: -58px;
    padding: 0 20px 20px;
    text-align: center;
  }

  .ring {
    padding: 5px;
    border-radius: 50%;
    background: var(--surface-1);
  }

  h1 {
    margin-top: 8px;
    font-weight: 550;
    font-size: 26px;
    line-height: 1.25;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  p {
    margin-top: 2px;
    color: var(--text-2);
  }

  .actions {
    display: flex;
    gap: 10px;
    justify-content: center;
    width: 100%;
    margin-top: 18px;
  }

  .actions > * {
    display: grid;
    flex: 0 1 116px;
    justify-items: center;
    gap: 4px;
    padding: 12px 8px 10px;
    border-radius: 20px;
    background: color-mix(in srgb, var(--person) 16%, var(--surface-1));
    color: color-mix(in srgb, var(--person) 55%, var(--text));
    font-weight: 600;
    font-size: 13px;
    text-decoration: none;
    transition:
      background 0.15s,
      border-radius 0.25s var(--ease),
      transform 0.15s var(--ease);
  }

  .actions > :hover {
    background: color-mix(in srgb, var(--person) 24%, var(--surface-1));
  }

  .actions > :active {
    border-radius: 32px;
    transform: scale(0.96);
  }

  .cards {
    display: grid;
    gap: 12px;
    align-items: start;
    padding: 0 16px calc(24px + var(--inset-bottom));
  }

  @container (min-width: 720px) {
    .cards {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  section {
    min-width: 0;
    padding: 12px 8px 8px 12px;
    border-radius: 22px;
    background: var(--surface-2);
  }

  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 4px 6px;
    color: color-mix(in srgb, var(--person) 55%, var(--text));
    font-weight: 650;
    font-size: 13px;
  }

  .item {
    display: flex;
    align-items: center;
    min-height: 56px;
    padding: 6px 0 6px 6px;
  }

  .item .icon-button {
    text-decoration: none;
  }

  .value {
    display: grid;
    flex: 1;
    justify-items: start;
    min-width: 0;
    font-size: 15px;
    overflow-wrap: anywhere;
    white-space: pre-line;
    user-select: text;
    -webkit-user-select: text;
  }

  .value a {
    color: inherit;
    text-decoration: none;
  }

  .value a:hover {
    text-decoration: underline;
  }

  .kind {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-2);
    font-size: 12px;
  }

  .kind b {
    padding: 0 8px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--person) 18%, var(--surface-1));
    color: color-mix(in srgb, var(--person) 55%, var(--text));
    font-weight: 600;
    font-size: 11px;
  }

  .soon {
    flex: none;
    margin-right: 6px;
    padding: 4px 10px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--person) 16%, var(--surface-1));
    font-weight: 550;
    font-size: 12px;
  }

  .lists {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 3px;
  }

  .lists span {
    padding: 3px 10px;
    border-radius: 10px;
    background: var(--surface-4);
    font-size: 13px;
  }
</style>
