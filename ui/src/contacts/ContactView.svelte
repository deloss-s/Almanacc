<script lang="ts">
  import type { Contact } from '../lib/api'
  import { account, accountTitle, app, attempt, mailAccounts, showSnackbar } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import { composeTo } from '../mail/mail.svelte'
  import { birthdayText } from './birthday'
  import { contacts, editContact, removeContact } from './contacts.svelte'
  import { labelName } from './labels'
  import { titleOf } from './people'

  let { contact }: { contact: Contact } = $props()

  const title = $derived(titleOf(contact) || t('contacts.noName'))
  const lists = $derived(contacts.lists.filter((list) => contact.lists.includes(list.id)))
  const readOnly = $derived(lists.some((list) => list.readOnly))
  const work = $derived([contact.jobTitle, contact.company].filter(Boolean).join(', '))

  const copy = (text: string) =>
    attempt(async () => {
      await navigator.clipboard.writeText(text)
      showSnackbar({ text: t('contacts.copied', { text }) }, 3)
    })
</script>

<article class="surface" aria-label={title}>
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
  <div class="person">
    <span class="initial" style:--account={account(contact.accountId)?.color}>
      {title.charAt(0).toUpperCase()}
    </span>
    <div>
      <h1>{title}</h1>
      {#if work && work !== title}<p>{work}</p>{/if}
    </div>
  </div>
  <dl>
    {#each contact.emails as item, index (index)}
      <div>
        <dt><Icon name="mail" size={20} /><span>{labelName(item.label) || t('contacts.emails')}</span></dt>
        <dd>
          <span class="value">{item.value}</span>
          {#if mailAccounts().length > 0}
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
        </dd>
      </div>
    {/each}
    {#each contact.phones as item, index (index)}
      <div>
        <dt><Icon name="phone" size={20} /><span>{labelName(item.label) || t('contacts.phones')}</span></dt>
        <dd>
          <span class="value">{item.value}</span>
          <IconButton
            icon="copy"
            size={20}
            label={t('contacts.copy', { text: item.value })}
            onclick={() => copy(item.value)}
          />
        </dd>
      </div>
    {/each}
    {#each contact.addresses as item, index (index)}
      <div>
        <dt><Icon name="place" size={20} /><span>{labelName(item.label) || t('contacts.addresses')}</span></dt>
        <dd>
          <span class="value"
            >{[item.street, [item.postalCode, item.city].filter(Boolean).join(' '), item.region, item.country]
              .filter(Boolean)
              .join('\n')}</span
          >
        </dd>
      </div>
    {/each}
    {#if contact.birthday}
      <div>
        <dt><Icon name="calendar" size={20} /><span>{t('contacts.birthday')}</span></dt>
        <dd><span class="value">{birthdayText(contact.birthday)}</span></dd>
      </div>
    {/if}
    {#if contact.notes}
      <div>
        <dt><Icon name="notes" size={20} /><span>{t('contacts.notes')}</span></dt>
        <dd><span class="value">{contact.notes}</span></dd>
      </div>
    {/if}
    <div>
      <dt><Icon name="people" size={20} /><span>{t('contacts.list')}</span></dt>
      <dd>
        <span class="value"
          >{accountTitle(account(contact.accountId))} · {lists.map((list) => list.name).join(', ')}</span
        >
      </dd>
    </div>
  </dl>
</article>

<style>
  article {
    height: 100%;
    padding: 0 24px 24px;
    overflow-y: auto;
  }

  header {
    display: flex;
    align-items: center;
    height: 60px;
    margin: 0 -12px;
  }

  .space {
    flex: 1;
  }

  .person {
    display: flex;
    align-items: center;
    gap: 20px;
    padding-bottom: 20px;
  }

  .person > div {
    min-width: 0;
  }

  .initial {
    display: grid;
    flex: none;
    place-items: center;
    width: 72px;
    height: 72px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--account) 20%, var(--surface-1));
    color: color-mix(in srgb, var(--account) 70%, var(--text));
    font-weight: 550;
    font-size: 30px;
  }

  h1 {
    font-weight: 500;
    font-size: 24px;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  p {
    color: var(--text-2);
  }

  dl {
    margin: 0;
  }

  dl > div {
    display: flex;
    gap: 16px;
    padding: 6px 0;
    border-top: 1px solid var(--outline-variant);
  }

  dt {
    display: flex;
    flex: none;
    align-items: center;
    align-self: flex-start;
    gap: 12px;
    width: 150px;
    min-height: 36px;
    color: var(--text-2);
  }

  dt span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  dd {
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    min-height: 36px;
    margin: 0;
  }

  .value {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
    user-select: text;
    -webkit-user-select: text;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    dt {
      width: 112px;
    }
  }
</style>
