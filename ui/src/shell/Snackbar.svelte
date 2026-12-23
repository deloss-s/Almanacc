<script lang="ts">
  import { app, runSnackbarAction } from '../lib/app.svelte'
  import { slideUp } from '../lib/motion'
</script>

<div class="region" role="status">
  {#if app.snackbar}
    {const { text, action } = $derived(app.snackbar ?? { text: '' })}
    <div class="snackbar" transition:slideUp>
      <span>{text}</span>
      {#if action}
        <button type="button" onclick={runSnackbarAction}>{action.label}</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .region {
    position: fixed;
    bottom: 28px;
    left: 108px;
    z-index: 60;
  }

  .snackbar {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 48px;
    max-width: 480px;
    padding: 6px 8px 6px 18px;
    border-radius: 12px;
    background: var(--inverse);
    color: var(--on-inverse);
    box-shadow: var(--shadow-3);
  }

  span {
    flex: 1;
    padding-right: 10px;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }

  button {
    height: 36px;
    padding: 0 12px;
    border-radius: 18px;
    color: var(--inverse-primary);
    font-weight: 650;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .region {
      right: 12px;
      /* Above the bottom bar and the round button. */
      bottom: calc(168px + var(--inset-bottom));
      left: 12px;
    }
  }
</style>
