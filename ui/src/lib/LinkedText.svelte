<!-- Plain text in which addresses can be clicked. The system chooses the app or the browser. -->
<script lang="ts">
  import { splitLinks } from './links'

  let { text }: { text: string } = $props()
</script>

<span
  >{#each splitLinks(text) as piece, index (index)}{#if piece.href}<a
        href={piece.href}
        title={piece.href}
        target="_blank"
        rel="noopener noreferrer">{piece.text}</a
      >{:else}{piece.text}{/if}{/each}</span
>

<style>
  a {
    color: var(--primary);
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, currentColor 45%, transparent);
    text-underline-offset: 2px;
  }

  a:hover {
    text-decoration-color: currentColor;
  }
</style>
