<script lang="ts">
  import type { Contact, Detail } from '../lib/api'
  import { account, accountTitle } from '../lib/app.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import Sortable from '../lib/Sortable.svelte'
  import Avatar from './Avatar.svelte'
  import { t } from '../lib/i18n'
  import DatePicker from '../lib/DatePicker.svelte'
  import { birthdayText } from './birthday'
  import { contacts, removeContact, saveContact } from './contacts.svelte'
  import { labelName, LABELS } from './labels'
  import { colorFor, moved, titleOf } from './people'

  let { contact }: { contact: Contact } = $props()

  const label = $derived(t(contact.id === null ? 'contacts.new' : 'contacts.edit'))
  const writable = $derived(contacts.lists.filter((list) => !list.readOnly))
  const accounts = $derived([...new Set(writable.map((list) => list.accountId))])
  const lists = $derived(writable.filter((list) => list.accountId === contact.accountId))
  /** The list of contacts without a label. If there is one, a contact can have several labels. */
  const main = $derived(lists.find((list) => list.isMain))
  const isEmpty = $derived(!titleOf(contact).trim())

  const close = () => (contacts.editing = undefined)

  function chooseAccount(id: number) {
    contact.accountId = id
    const own = writable.filter((list) => list.accountId === id)
    const first = own.find((list) => list.isMain) ?? own[0]
    contact.lists = first ? [first.id] : []
  }

  function toggleLabel(id: number, on: boolean) {
    const others = contact.lists.filter((other) => other !== id && other !== main?.id)
    contact.lists = on ? [...others, id] : others
    if (contact.lists.length === 0 && main) contact.lists = [main.id]
  }
</script>

{#snippet kind(item: { label: string }, kinds: readonly string[])}
  <select class="kind" aria-label={t('contacts.kind')} bind:value={item.label}>
    <option value="">{t('label.none')}</option>
    {#each kinds.includes(item.label) || !item.label ? kinds : [...kinds, item.label] as name (name)}
      <option value={name}>{labelName(name)}</option>
    {/each}
  </select>
{/snippet}

{#snippet details(
  title: string,
  add: string,
  type: 'email' | 'tel',
  items: Detail[],
  kinds: readonly string[],
)}
  <fieldset>
    <legend><Icon name={type === 'tel' ? 'phone' : 'mail'} size={18} />{title}</legend>
    <Sortable
      {items}
      name={(item) => item.value || title}
      onmove={(from, to) => items.splice(0, items.length, ...moved(items, from, to))}
    >
      {#snippet row(item, index)}
      <div class="detail">
        <input
          {type}
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          maxlength="500"
          aria-label={title}
          bind:value={item.value}
        />
        {@render kind(item, kinds)}
        <IconButton
          icon="close"
          size={20}
          label={t('contacts.remove', { name: item.value || title })}
          onclick={() => items.splice(index, 1)}
        />
      </div>
      {/snippet}
    </Sortable>
    <button
      type="button"
      class="button text"
      onclick={() => items.push({ label: type === 'tel' ? 'mobile' : 'home', value: '' })}
      ><Icon name="add" size={20} />{add}</button
    >
  </fieldset>
{/snippet}

<Dialog {label} width={560} onclose={close}>
  <!-- Servers have addresses of many forms, so the browser does not judge them. -->
  <form
    novalidate
    style:--person={colorFor(contact)}
    onsubmit={(event) => {
      event.preventDefault()
      if (!isEmpty) void saveContact(contact)
    }}
  >
    <header>
      <Avatar {contact} size={64} />
      <div>
        <h2>{label}</h2>
        <p>{titleOf(contact)}</p>
      </div>
    </header>
    <div class="columns">
      <label class="field">
        {t('contacts.givenName')}
        <!-- svelte-ignore a11y_autofocus -->
        <input
          type="text"
          autocomplete="off"
          maxlength="200"
          autofocus={contact.id === null}
          bind:value={contact.givenName}
        />
      </label>
      <label class="field">
        {t('contacts.familyName')}
        <input type="text" autocomplete="off" maxlength="200" bind:value={contact.familyName} />
      </label>
      <label class="field">
        {t('contacts.middleName')}
        <input type="text" autocomplete="off" maxlength="200" bind:value={contact.middleName} />
      </label>
      <div class="field">
        <span>{t('contacts.birthday')}</span>
        {#if contact.birthday?.startsWith('--')}
          <span class="yearless">
            {birthdayText(contact.birthday)}
            <IconButton
              icon="close"
              size={20}
              label={t('contacts.remove', { name: t('contacts.birthday') })}
              onclick={() => (contact.birthday = null)}
            />
          </span>
        {:else}
          <span class="day">
            <DatePicker
              value={contact.birthday}
              label={t('contacts.birthday')}
              onchange={(day) => (contact.birthday = day)}
            />
            {#if contact.birthday}
              <IconButton
                icon="close"
                size={20}
                label={t('contacts.remove', { name: t('contacts.birthday') })}
                onclick={() => (contact.birthday = null)}
              />
            {/if}
          </span>
        {/if}
      </div>
      <label class="field">
        {t('contacts.company')}
        <input type="text" autocomplete="off" maxlength="200" bind:value={contact.company} />
      </label>
      <label class="field">
        {t('contacts.jobTitle')}
        <input type="text" autocomplete="off" maxlength="200" bind:value={contact.jobTitle} />
      </label>
    </div>
    {@render details(t('contacts.phones'), t('contacts.addPhone'), 'tel', contact.phones, LABELS)}
    {@render details(t('contacts.emails'), t('contacts.addEmail'), 'email', contact.emails, [
      'home',
      'work',
      'other',
    ])}
    <fieldset>
      <legend><Icon name="place" size={18} />{t('contacts.addresses')}</legend>
      {#each contact.addresses as item, index (item)}
        <div class="address">
          <input type="text" placeholder={t('contacts.street')} aria-label={t('contacts.street')} maxlength="500" bind:value={item.street} />
          <input type="text" placeholder={t('contacts.postalCode')} aria-label={t('contacts.postalCode')} maxlength="50" bind:value={item.postalCode} />
          <input type="text" placeholder={t('contacts.city')} aria-label={t('contacts.city')} maxlength="200" bind:value={item.city} />
          <input type="text" placeholder={t('contacts.region')} aria-label={t('contacts.region')} maxlength="200" bind:value={item.region} />
          <input type="text" placeholder={t('contacts.country')} aria-label={t('contacts.country')} maxlength="200" bind:value={item.country} />
          <div class="end">
            {@render kind(item, ['home', 'work', 'other'])}
            <IconButton
              icon="close"
              size={20}
              label={t('contacts.remove', { name: item.street || t('contacts.addresses') })}
              onclick={() => contact.addresses.splice(index, 1)}
            />
          </div>
        </div>
      {/each}
      <button
        type="button"
        class="button text"
        onclick={() =>
          contact.addresses.push({
            label: 'home',
            street: '',
            city: '',
            region: '',
            postalCode: '',
            country: '',
          })}><Icon name="add" size={20} />{t('contacts.addAddress')}</button
      >
    </fieldset>
    <label class="field">
      {t('contacts.notes')}
      <textarea rows="2" maxlength="8192" bind:value={contact.notes}></textarea>
    </label>
    {#if contact.id === null && accounts.length > 1}
      <label class="field">
        {t('contacts.account')}
        <select
          value={contact.accountId}
          onchange={(event) => chooseAccount(Number(event.currentTarget.value))}
        >
          {#each accounts as id (id)}<option value={id}>{accountTitle(account(id))}</option>{/each}
        </select>
      </label>
    {/if}
    {#if main}
      {#if lists.length > 1}
        <fieldset>
          <legend><Icon name="people" size={18} />{t('contacts.labels')}</legend>
          <div class="labels">
            {#each lists.filter((list) => !list.isMain) as list (list.id)}
              <label>
                <input
                  type="checkbox"
                  class="checkbox"
                  checked={contact.lists.includes(list.id)}
                  onchange={(event) => toggleLabel(list.id, event.currentTarget.checked)}
                />
                {list.name}
              </label>
            {/each}
          </div>
        </fieldset>
      {/if}
    {:else}
      <label class="field">
        {t('contacts.list')}
        <select bind:value={() => contact.lists[0], (id) => (contact.lists = id ? [id] : [])}>
          {#each lists as list (list.id)}<option value={list.id}>{list.name}</option>{/each}
        </select>
      </label>
    {/if}
    <footer>
      {#if contact.id !== null}
        <button type="button" class="button text danger" onclick={() => removeContact(contact)}
          >{t('action.delete')}</button
        >
      {/if}
      <span></span>
      <button type="button" class="button text" onclick={close}>{t('action.cancel')}</button>
      <button type="submit" class="button filled" disabled={isEmpty}>{t('action.save')}</button>
    </footer>
  </form>
</Dialog>

<style>
  .day {
    display: flex;
    gap: 4px;
  }

  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
  }

  header {
    display: flex;
    align-items: center;
    gap: 16px;
    margin: -20px -20px 0;
    padding: 20px;
    background: linear-gradient(
      120deg,
      color-mix(in srgb, var(--person) 26%, var(--surface-raised)),
      color-mix(in srgb, var(--person) 6%, var(--surface-raised))
    );
  }

  header > div {
    min-width: 0;
  }

  h2 {
    font-size: 22px;
  }

  p {
    overflow: hidden;
    color: var(--text-2);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The date would be wider than its column on a phone. */
  .columns input {
    min-width: 0;
    width: 100%;
  }

  .columns,
  .address {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  .address {
    gap: 8px;
    margin-bottom: 8px;
  }

  .address > :first-child {
    grid-column: 1 / -1;
  }

  fieldset {
    display: grid;
    gap: 8px;
    min-width: 0;
    margin: 0;
    padding: 12px;
    border: 0;
    border-radius: 20px;
    background: color-mix(in srgb, var(--text) 4%, transparent);
  }

  legend {
    display: flex;
    float: left;
    align-items: center;
    gap: 8px;
    color: color-mix(in srgb, var(--person) 55%, var(--text));
    font-weight: 650;
    font-size: 13px;
  }

  .detail {
    padding: 4px 0;
  }

  .detail,
  .end {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .detail input,
  .address input,
  .kind {
    flex: 1;
    width: 100%;
    min-width: 0;
    height: 40px;
    padding: 0 12px;
    border: 1px solid var(--outline);
    border-radius: 12px;
    background: transparent;
  }

  .detail .kind {
    flex: 0 0 120px;
  }

  .button.text {
    justify-self: start;
  }

  .yearless {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 40px;
    color: var(--text);
    font-size: 14px;
  }

  .labels {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 20px;
  }

  .labels label {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 32px;
    cursor: pointer;
  }

  footer {
    display: flex;
    gap: 8px;
  }

  footer span {
    flex: 1;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .detail input,
    .address input,
    .kind {
      height: 44px;
      font-size: 16px;
    }
  }
</style>
