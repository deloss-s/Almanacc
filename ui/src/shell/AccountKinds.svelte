<script lang="ts">
  import { ACCOUNT_KINDS, type AccountKind } from '../lib/accounts'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'

  let { onselect }: { onselect: (kind: AccountKind) => void } = $props()
</script>

<!-- The kinds of accounts that can be added, in the same order everywhere. -->
<div class="kinds">
  {#each ACCOUNT_KINDS as { id, label, services, ready } (id)}
    <button type="button" disabled={!ready} onclick={() => onselect(id)}>
      <span class="icon"><Icon name={services.includes('mail') ? 'mail' : 'calendar'} size={20} /></span>
      <span class="text">
        {t(label)}
        <small>
          {ready ? services.map((service) => t(`section.${service}`)).join(' · ') : t('account.later')}
        </small>
      </span>
      {#if ready}<Icon name="right" size={20} />{/if}
    </button>
  {/each}
</div>

<style>
  .kinds {
    display: grid;
    gap: 6px;
    width: 100%;
  }

  button {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 54px;
    padding: 6px 14px 6px 10px;
    border-radius: 14px;
    background: var(--card, var(--surface-3));
    text-align: start;
    transition: background 0.15s;
  }

  button:hover:enabled {
    background: var(--surface-4);
  }

  .icon {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: var(--surface-1);
    color: var(--primary);
  }

  .text {
    flex: 1;
    font-weight: 550;
  }

  small {
    display: block;
    color: var(--text-2);
    font-weight: 400;
    font-size: 12px;
  }
</style>
