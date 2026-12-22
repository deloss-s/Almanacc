<script lang="ts">
  let { size = 30 }: { size?: number } = $props()
  const id = $props.id()
</script>

<!-- The same drawing as src-tauri/icons/variants/5-dots.svg. -->
<svg viewBox="0 0 48 48" width={size} height={size} aria-hidden="true">
  <defs><clipPath {id}><rect x="4" y="7" width="40" height="37" rx="9"/></clipPath></defs>
  <g clip-path={`url(#${id})`}>
    <path d="M4 7h40v37H4z" fill="#e8f0fe"/>
    <path d="M4 7h40v10.5L26.8 27.2a5 5 0 0 1-5.6 0L4 17.5z" fill="#4285f4"/>
  </g>
  <rect x="13" y="3" width="4.5" height="9" rx="2.25" fill="#174ea6"/>
  <rect x="30.5" y="3" width="4.5" height="9" rx="2.25" fill="#174ea6"/>
  <rect x="9.5" y="32" width="7" height="7" rx="2.3" fill="#34a853"/>
  <rect x="20.5" y="32" width="7" height="7" rx="2.3" fill="#fbbc04"/>
  <rect x="31.5" y="32" width="7" height="7" rx="2.3" fill="#ea4335"/>
</svg>
