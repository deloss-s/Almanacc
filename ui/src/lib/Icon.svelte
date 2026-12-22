<script lang="ts">
  import { icons, type IconName } from './icons'

  let { name, size = 22 }: { name: IconName; size?: number } = $props()
</script>

<svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true"><path d={icons[name]} /></svg>

<style>
  svg {
    flex: none;
    fill: currentColor;
  }
</style>
