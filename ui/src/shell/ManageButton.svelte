<!-- Leads from a side panel to the place where its lists are created, exported and so on. -->
<script lang="ts">
  import { app, openSettings } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'

  function manage() {
    const [only, ...others] = app.accounts
    app.drawerOpen = false
    if (only && others.length === 0) app.accountOpen = { account: only }
    else openSettings('accounts')
  }
</script>

<button type="button" class="nav-item" onclick={manage}>
  <Icon name="settings" size={20} />
  <span class="label">{t('collection.manage')}</span>
</button>

<style>
  button {
    flex: none;
    margin-top: 8px;
    color: var(--text-2);
  }
</style>
