<!-- The initials of a person on a color that is always the same for the name. -->
<script lang="ts">
  import type { Contact } from '../lib/api'
  import { colorFor, initialsOf } from './people'

  let { contact, size = 44 }: { contact: Contact; size?: number } = $props()
</script>

<span class="avatar" aria-hidden="true" style:--person={colorFor(contact)} style:--size={`${size}px`}>
  {initialsOf(contact)}
</span>

<style>
  .avatar {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--size);
    height: var(--size);
    border-radius: 50%;
    background: linear-gradient(
      140deg,
      color-mix(in srgb, var(--person) 72%, #fff),
      var(--person) 75%
    );
    color: #fff;
    font-weight: 600;
    font-size: calc(var(--size) * 0.36);
    letter-spacing: 0.02em;
  }
</style>
