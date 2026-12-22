<script lang="ts">
  import type { MouseEventHandler } from 'svelte/elements'
  import Icon from './Icon.svelte'
  import type { IconName } from './icons'

  interface Props {
    icon: IconName
    label: string
    onclick: MouseEventHandler<HTMLButtonElement>
    size?: number
    pressed?: boolean
    disabled?: boolean
    accent?: boolean
  }

  let { icon, label, onclick, size = 20, pressed, disabled, accent }: Props = $props()
</script>

<button
  type="button"
  class={['icon-button', { accent }]}
  title={label}
  aria-label={label}
  aria-pressed={pressed}
  {disabled}
  {onclick}
>
  <Icon name={icon} {size} />
</button>
