<script lang="ts">
  import { app, refreshAll } from '../lib/app.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
</script>

<span class={{ spinning: app.refreshing || app.syncing }}>
  <IconButton icon="sync" label={t('action.refresh')} onclick={refreshAll} />
</span>

<style>
  span {
    display: grid;
    flex: none;
    /* Beside a search field, too, it stays at the right edge. */
    margin-left: auto;
  }

  .spinning :global(svg) {
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(-360deg);
    }
  }
</style>
