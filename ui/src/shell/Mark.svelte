<script lang="ts">
  let { size = 30 }: { size?: number } = $props()
</script>

<!-- The same drawing as src-tauri/icons/variants/1-flap.svg. -->
<svg viewBox="0 0 48 48" width={size} height={size} aria-hidden="true">
  <rect x="4" y="7" width="40" height="37" rx="9" fill="#d3e3fd"/>
  <path d="M4 17.5V16a9 9 0 0 1 9-9h22a9 9 0 0 1 9 9v1.5L26.8 29.2a5 5 0 0 1-5.6 0z" fill="#0b57d0"/>
  <rect x="13" y="3" width="4.5" height="9" rx="2.25" fill="#7fb2ff"/>
  <rect x="30.5" y="3" width="4.5" height="9" rx="2.25" fill="#7fb2ff"/>
  <rect x="31" y="32" width="7.5" height="7.5" rx="2.5" fill="#0b57d0"/>
</svg>
