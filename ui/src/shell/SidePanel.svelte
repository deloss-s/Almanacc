<script lang="ts">
  import type { Snippet } from 'svelte'
  import { app, openSection, hasDrawer } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import { t } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import Resizer from '../lib/Resizer.svelte'
  import Wordmark from './Wordmark.svelte'

  let { label, children }: { label: string; children: Snippet } = $props()

  backCloses(
    () => hasDrawer() && app.drawerOpen,
    () => (app.drawerOpen = false),
  )
</script>

<!-- The section panel: beside the content on a computer, a drawer on a phone or tablet. -->
{#if hasDrawer()}
  {#if app.drawerOpen}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scrim" onclick={() => (app.drawerOpen = false)}></div>
    <aside class="drawer" aria-label={label}>
      <div class="brand"><Wordmark /></div>
      <div class="scroll">{@render children()}</div>
      <!-- On a wider screen the rail has these. -->
      {#if app.narrow}
      <button type="button" class="nav-item" onclick={() => openSection('accounts')}>
        <Icon name="people" size={20} />
        <span class="label">{t('settings.accounts')}</span>
      </button>
      <button
        type="button"
        class="nav-item"
        onclick={() => {
          app.drawerOpen = false
          app.settingsOpen = true
        }}
      >
        <Icon name="settings" size={20} />
        <span class="label">{t('settings.title')}</span>
      </button>
      {/if}
    </aside>
  {/if}
{:else if app.prefs.panelOpen}
  <aside aria-label={label} style:width={`${app.prefs.panelWidth}px`}>
    <div class="scroll">{@render children()}</div>
  </aside>
  <Resizer label={t('panel.resize')} bind:value={app.prefs.panelWidth} min={200} max={360} />
{/if}

<style>
  aside {
    display: flex;
    flex: none;
    flex-direction: column;
    min-height: 0;
    padding: 12px 0 12px 4px;
  }

  .scroll {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow-y: auto;
    /* Room for the shadow of the main button. */
    margin: -4px;
    padding: 4px;
  }

  .scrim {
    position: fixed;
    inset: 0;
    z-index: 20;
    background: rgb(0 0 0 / 0.36);
  }

  .drawer {
    position: fixed;
    inset: 0 auto 0 0;
    z-index: 21;
    width: min(320px, 86vw);
    padding: calc(12px + var(--inset-top)) 12px calc(12px + var(--inset-bottom));
    border-radius: 0 28px 28px 0;
    background: var(--bg);
    box-shadow: var(--shadow-3);
    animation: drawer 0.2s var(--ease);
  }

  .brand {
    padding: 8px 12px 20px;
  }

  @keyframes drawer {
    from {
      transform: translateX(-100%);
    }
  }
</style>
