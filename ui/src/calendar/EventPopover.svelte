<script lang="ts">
  import { app } from '../lib/app.svelte'
  import Icon from '../lib/Icon.svelte'
  import IconButton from '../lib/IconButton.svelte'
  import { t } from '../lib/i18n'
  import { backCloses } from '../lib/layers.svelte'
  import { calendar, calendarOf, canEdit, edit, remove, save, timeText, type Popover } from './calendar.svelte'

  let { popover }: { popover: Popover } = $props()

  const { event } = $derived(popover)
  const own = $derived(calendarOf(event))
  const close = () => (calendar.popover = undefined)

  let element = $state<HTMLDivElement>()
  let width = $state(0)
  let height = $state(0)

  $effect(() => {
    const before = document.activeElement
    element?.querySelector<HTMLElement>('input, button')?.focus()
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus()
    }
  })
  backCloses(() => true, close)

  const fit = (value: number, size: number, space: number) =>
    `${Math.max(12, Math.min(value, space - size - 12))}px`
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="cover" onclick={close}></div>
<div
  class={['popover', { sheet: app.narrow }]}
  role="dialog"
  tabindex="-1"
  aria-label={event.title || t('calendar.new')}
  bind:this={element}
  bind:offsetWidth={width}
  bind:offsetHeight={height}
  style:left={app.narrow ? undefined : fit(popover.x + 12, width, window.innerWidth)}
  style:top={app.narrow ? undefined : fit(popover.y - 24, height, window.innerHeight)}
  onkeydown={(key) => {
    key.stopPropagation()
    if (key.key === 'Escape') close()
  }}
>
  {#if event.id === null}
    <form
      onsubmit={(submit) => {
        submit.preventDefault()
        void save(event)
      }}
    >
      <input
        type="text"
        class="title"
        placeholder={t('calendar.title')}
        aria-label={t('calendar.title')}
        bind:value={popover.event.title}
      />
      <p>{timeText(event, true)}</p>
      <label class="field">
        {t('calendar.calendar')}
        <select bind:value={popover.event.calendarId}>
          {#each calendar.calendars.filter((item) => !item.readOnly) as item (item.id)}
            <option value={item.id}>{item.name}</option>
          {/each}
        </select>
      </label>
      <footer>
        <button type="button" class="button text" onclick={() => edit(event)}>
          {t('calendar.moreOptions')}
        </button>
        <button type="submit" class="button filled">{t('action.save')}</button>
      </footer>
    </form>
  {:else}
    <header>
      {#if canEdit(event)}
        <IconButton icon="edit" label={t('action.edit')} onclick={() => edit(event)} />
        <IconButton icon="trash" label={t('action.delete')} onclick={() => remove(event)} />
      {/if}
      <IconButton icon="close" label={t('action.close')} onclick={close} />
    </header>
    <h2><span class="dot" style:background={own?.color}></span>{event.title}</h2>
    <p class="when">{timeText(event, true)}</p>
    {#if event.location}<p><Icon name="place" size={18} />{event.location}</p>{/if}
    {#if event.guests}<p><Icon name="people" size={18} />{event.guests}</p>{/if}
    {#if event.reminderMinutes !== null}
      <p>
        <Icon name="bell" size={18} />{t('calendar.minutesBefore', {
          count: event.reminderMinutes,
        })}
      </p>
    {/if}
    {#if event.description}<p><Icon name="notes" size={18} />{event.description}</p>{/if}
    <p>
      <Icon name={own?.readOnly ? 'lock' : 'calendar'} size={18} />{own?.name}
      {#if own?.readOnly}· {t('calendar.readOnly')}{/if}
    </p>
  {/if}
</div>

<style>
  .cover {
    position: fixed;
    inset: 0;
    z-index: 40;
  }

  .popover {
    position: fixed;
    z-index: 41;
    width: 340px;
    padding: 12px 20px 20px;
    border-radius: 24px;
    outline: 0;
    background: var(--surface-raised);
    box-shadow: var(--shadow-3);
    animation: pop 0.14s var(--ease);
    user-select: text;
    -webkit-user-select: text;
  }

  .popover.sheet {
    inset: auto 0 0;
    width: 100%;
    padding-bottom: calc(24px + var(--inset-bottom));
    border-radius: 28px 28px 0 0;
    animation: rise 0.2s var(--ease);
  }

  .cover:has(+ .sheet) {
    background: rgb(0 0 0 / 0.36);
  }

  header {
    display: flex;
    justify-content: flex-end;
    margin-right: -8px;
  }

  h2 {
    display: flex;
    align-items: baseline;
    gap: 12px;
    font-size: 20px;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  p {
    display: flex;
    gap: 12px;
    margin-top: 10px;
    color: var(--text-2);
    overflow-wrap: anywhere;
  }

  .when {
    margin-top: 2px;
    padding-left: 22px;
  }

  form {
    display: grid;
    gap: 12px;
    padding-top: 8px;
  }

  form p {
    margin: 0;
  }

  .title {
    width: 100%;
    height: 44px;
    border: 0;
    border-bottom: 2px solid var(--primary);
    outline: 0;
    background: none;
    font-size: 20px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
