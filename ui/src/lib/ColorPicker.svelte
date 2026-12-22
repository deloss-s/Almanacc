<script lang="ts">
  import { COLORS, fromHsv, parseColor, toHsv } from './colors'
  import { t } from './i18n'

  let { value = $bindable() }: { value: string } = $props()

  // Kept apart from the color: gray has no hue, and the slider must not jump.
  let hsv = $state(toHsv(value))
  let text = $state(value)
  let custom = $state(!COLORS.includes(value))

  function choose(color: string) {
    value = color
    text = color
    hsv = toHsv(color)
  }

  function slide() {
    value = fromHsv(hsv)
    text = value
  }

  function type() {
    const color = parseColor(text)
    if (!color) return
    value = color
    hsv = toHsv(color)
  }

  const SLIDERS = $derived([
    {
      key: 'hue' as const,
      label: t('color.hue'),
      max: 360,
      track: 'red, yellow, lime, cyan, blue, magenta, red',
    },
    {
      key: 'saturation' as const,
      label: t('color.saturation'),
      max: 100,
      track: `${fromHsv({ ...hsv, saturation: 0 })}, ${fromHsv({ ...hsv, saturation: 100 })}`,
    },
    {
      key: 'brightness' as const,
      label: t('color.brightness'),
      max: 100,
      track: `#000, ${fromHsv({ ...hsv, brightness: 100 })}`,
    },
  ])
</script>

<div class="picker">
  <div class="colors" role="group" aria-label={t('account.color')}>
    {#each COLORS as color, index (color)}
      <button
        type="button"
        aria-label={t('account.color.pick', { number: index + 1 })}
        aria-pressed={value === color}
        style:background={color}
        onclick={() => choose(color)}
      ></button>
    {/each}
    <button
      type="button"
      class="custom"
      title={t('color.custom')}
      aria-label={t('color.custom')}
      aria-expanded={custom}
      aria-pressed={!COLORS.includes(value)}
      onclick={() => (custom = !custom)}
    ></button>
  </div>
  {#if custom}
    <div class="own">
      <span class="preview" style:background={value}></span>
      <div class="sliders">
        {#each SLIDERS as { key, label, max, track } (key)}
          <input
            type="range"
            min="0"
            {max}
            title={label}
            aria-label={label}
            style:--track={`linear-gradient(to right, ${track})`}
            bind:value={hsv[key]}
            oninput={slide}
          />
        {/each}
      </div>
      <input
        type="text"
        class="code"
        aria-label={t('color.code')}
        aria-invalid={!parseColor(text)}
        maxlength="7"
        autocapitalize="off"
        autocomplete="off"
        spellcheck="false"
        bind:value={text}
        oninput={type}
        onblur={() => (text = value)}
      />
    </div>
  {/if}
</div>

<style>
  .picker {
    display: grid;
    gap: 14px;
  }

  .colors {
    display: grid;
    grid-template-columns: repeat(8, 28px);
    justify-content: space-between;
    gap: 10px 8px;
  }

  .colors button {
    width: 28px;
    height: 28px;
    border-radius: 50%;
  }

  .colors button[aria-pressed='true'] {
    outline: 2px solid var(--text);
    outline-offset: 2px;
  }

  .custom {
    background: conic-gradient(red, yellow, lime, cyan, blue, magenta, red);
  }

  .own {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .preview {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 12px;
  }

  .sliders {
    display: grid;
    flex: 1;
    gap: 10px;
    min-width: 0;
  }

  input[type='range'] {
    width: 100%;
    height: 16px;
    margin: 0;
    border-radius: 8px;
    background: var(--track);
    appearance: none;
    cursor: pointer;
  }

  input[type='range']::-webkit-slider-thumb {
    width: 20px;
    height: 20px;
    border: 3px solid #fff;
    border-radius: 50%;
    background: transparent;
    box-shadow: 0 0 0 1px rgb(0 0 0 / 0.4), 0 1px 3px rgb(0 0 0 / 0.4);
    appearance: none;
  }

  .code {
    flex: none;
    width: 92px;
    height: 40px;
    padding: 0 10px;
    border: 1px solid var(--outline);
    border-radius: 12px;
    background: transparent;
  }

  .code[aria-invalid='true'] {
    border-color: var(--danger);
  }
</style>
