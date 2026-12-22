<script lang="ts">
  import { app, hasDrawer } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'

  interface Props {
    label: string
    /** What can be typed besides words. */
    hint?: string
    value: string
    oninput: (text: string) => void
  }

  let { label, hint, value, oninput }: Props = $props()

  function togglePanel() {
    if (hasDrawer()) app.drawerOpen = true
    else app.prefs.panelOpen = !app.prefs.panelOpen
  }
</script>

<div class="search" role="search">
  <IconButton icon="menu" label={t('panel.toggle')} onclick={togglePanel} />
  {#if !app.narrow}<span class="glass"><Icon name="search" size={20} /></span>{/if}
  <input
    data-search
    type="text"
    enterkeyhint="search"
    placeholder={label}
    title={hint}
    aria-label={label}
    {value}
    oninput={(event) => oninput(event.currentTarget.value)}
    onkeydown={(event) => {
      if (event.key !== 'Escape' && event.key !== 'Enter') return
      if (event.key === 'Escape') oninput('')
      event.currentTarget.blur()
    }}
  />
  {#if value}
    <IconButton icon="close" label={t('search.clear')} onclick={() => oninput('')} />
  {/if}
</div>

<style>
  .search {
    display: flex;
    flex: 1;
    align-items: center;
    max-width: 720px;
    height: 44px;
    padding: 0 4px;
    border-radius: 24px;
    background: var(--surface-3);
    transition: background 0.15s;
  }

  .search:focus-within {
    background: var(--surface-raised);
    box-shadow: var(--shadow-1);
  }

  .glass {
    display: grid;
    padding: 0 10px 0 4px;
    color: var(--text-2);
  }

  input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0 8px 0 0;
    border: 0;
    outline: 0;
    background: none;
    font-size: 16px;
  }

  input::placeholder {
    color: var(--text-2);
  }
</style>
