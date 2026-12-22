<script lang="ts">
  import { servicesOf } from '../lib/accounts'
  import * as api from '../lib/api'
  import { accountTitle, app, attempt, openSection, problemText, reload } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'

  const setDemo = (enabled: boolean) =>
    attempt(async () => {
      await api.setDemoMode(enabled)
      await reload()
    })
  import SyncButton from './SyncButton.svelte'
</script>

<main class="section">
  <div class="topbar">
    {#if app.narrow}
      <IconButton icon="back" label={t('message.back')} onclick={() => openSection('mail')} />
    {/if}
    <h1>{t('settings.accounts')}</h1>
    <span class="space"></span>
    <SyncButton />
    {#if !app.info?.demoMode}
      <button type="button" class="button filled" onclick={() => (app.accountOpen = {})}>
        <Icon name="add" size={20} />{t('account.add')}
      </button>
    {/if}
  </div>
  <div class="surface page">
    <ul>
      {#each app.accounts as account (account.id)}
        <li>
          <button type="button" class="account" onclick={() => (app.accountOpen = { account })}>
            <span class="avatar" style:--account={account.color} aria-hidden="true">
              {accountTitle(account).slice(0, 1).toUpperCase()}
            </span>
            <span class="who">
              <strong>{accountTitle(account)}</strong>
              {#if accountTitle(account) !== account.address}<small>{account.address}</small>{/if}
              {#if account.problem}
                <small class="problem">{problemText(account.problem, account.kind)}</small>
              {/if}
            </span>
            <span class="tags">
              {#each servicesOf(account) as service (service)}
                <span class={['tag', { off: !account[service] }]}>
                  {t(`section.${service}`)}{account[service] ? '' : ` · ${t('account.off')}`}
                </span>
              {/each}
            </span>
            <Icon name="right" size={20} />
          </button>
        </li>
      {/each}
    </ul>
    <footer>
      {#if app.info?.demoMode}
        <span>{t('settings.demo')}</span>
        <button type="button" class="button text" onclick={() => setDemo(false)}>
          {t('demo.leave')}
        </button>
        {#if app.info.accountsSupported}<small>{t('settings.demoAccounts')}</small>{/if}
      {:else}
        <button type="button" class="button text" onclick={() => setDemo(true)}>
          {t('welcome.demo')}
        </button>
      {/if}
    </footer>
  </div>
</main>

<style>
  .section {
    padding-left: 8px;
  }

  h1 {
    padding-left: 12px;
    font-weight: 500;
    font-size: 22px;
  }

  .space {
    flex: 1;
  }

  .page {
    flex: 1;
    overflow-y: auto;
    padding: 16px;
  }

  ul,
  footer {
    max-width: 760px;
    margin: 0 auto;
  }

  ul {
    display: grid;
    gap: 6px;
  }

  .account {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    min-height: 64px;
    padding: 10px 14px;
    border-radius: 16px;
    background: var(--surface-2);
    text-align: start;
    transition: background 0.15s;
  }

  .account:hover {
    background: var(--surface-3);
  }

  .account > :global(svg) {
    flex: none;
    color: var(--text-3);
  }

  .avatar {
    display: grid;
    flex: none;
    place-items: center;
    width: 38px;
    height: 38px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--account) 20%, var(--surface-1));
    color: color-mix(in srgb, var(--account) 60%, var(--text));
    font-weight: 600;
    font-size: 16px;
  }

  .who {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  strong {
    font-weight: 600;
  }

  small {
    display: block;
    color: var(--text-2);
    font-size: 13px;
  }

  .problem {
    color: var(--danger);
  }

  .tags {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
  }

  .tag {
    padding: 2px 10px;
    border-radius: 10px;
    background: var(--primary-container);
    color: var(--on-primary-container);
    font-weight: 550;
    font-size: 12px;
    white-space: nowrap;
  }

  .tag.off {
    background: var(--surface-4);
    color: var(--text-2);
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 12px;
    padding-top: 12px;
    color: var(--text-2);
  }

  footer small {
    width: 100%;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .section {
      padding-left: 0;
    }

    h1 {
      padding-left: 0;
    }
  }
</style>
