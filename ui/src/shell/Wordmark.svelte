<script lang="ts">
  import Mark from './Mark.svelte'
</script>

<span class="wordmark"><Mark /><span>Almana<b>cc</b></span></span>

<style>
  .wordmark {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 21px;
    font-weight: 500;
    letter-spacing: -0.01em;
  }

  b {
    color: var(--primary);
    font-weight: inherit;
  }
</style>
