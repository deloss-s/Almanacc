<script lang="ts">
  import type { CalendarEvent } from '../lib/api'
  import { account, accountTitle } from '../lib/app.svelte'
  import { atMinutes, fromIso, fromSeconds, minutesOfDay, toIso, toSeconds } from '../lib/dates'
  import Dialog from '../lib/Dialog.svelte'
  import { t } from '../lib/i18n'
  import { calendar, edit, remove, save } from './calendar.svelte'

  let { event }: { event: CalendarEvent } = $props()

  const REMINDERS = [0, 5, 10, 30, 60, 1440]

  // The form edits a copy, which starts from the event once.
  // svelte-ignore state_referenced_locally
  const { time } = event
  const now = toSeconds(atMinutes(calendar.date, 9 * 60))
  const from = fromSeconds(time.kind === 'timed' ? time.startsAt : now)
  const to = fromSeconds(time.kind === 'timed' ? time.endsAt : now + 3600)
  const clock = (date: Date) => {
    const minutes = minutesOfDay(date)
    const part = (value: number) => String(value).padStart(2, '0')
    return `${part(Math.floor(minutes / 60))}:${part(minutes % 60)}`
  }

  const onOwnServer = $derived.by(() => {
    const own = calendar.calendars.find((item) => item.id === event.calendarId)
    return own && account(own.accountId)?.kind === 'caldav'
  })

  let allDay = $state(time.kind === 'allDay')
  let startDate = $state(time.kind === 'allDay' ? time.startDate : toIso(from))
  let endDate = $state(time.kind === 'allDay' ? time.endDate : toIso(to))
  let startTime = $state(clock(from))
  let endTime = $state(clock(to))

  const moment = (date: string, text: string) => {
    const [hours = 0, minutes = 0] = text.split(':').map(Number)
    return toSeconds(atMinutes(fromIso(date), hours * 60 + minutes))
  }
  const complete = $derived(Boolean(startDate && endDate && (allDay || (startTime && endTime))))
  const reversed = $derived(
    allDay ? endDate < startDate : moment(endDate, endTime) < moment(startDate, startTime),
  )

  /** Moving the start keeps the length in days. */
  function moveStart(value: string) {
    if (value && startDate && endDate) {
      const length = fromIso(endDate).getTime() - fromIso(startDate).getTime()
      endDate = toIso(new Date(fromIso(value).getTime() + length + 3_600_000))
    }
    startDate = value
  }

  function onsubmit(submit: SubmitEvent) {
    submit.preventDefault()
    if (!complete || reversed) return
    void save({
      ...event,
      time: allDay
        ? { kind: 'allDay', startDate, endDate }
        : {
            kind: 'timed',
            startsAt: moment(startDate, startTime),
            endsAt: moment(endDate, endTime),
          },
    })
  }

  const heading = $derived(t(event.id === null ? 'calendar.new' : 'calendar.edit'))
</script>

<Dialog label={heading} width={560} onclose={() => edit(undefined)}>
  <form {onsubmit}>
    <h2>{heading}</h2>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      type="text"
      class="title"
      autofocus
      placeholder={t('calendar.title')}
      aria-label={t('calendar.title')}
      bind:value={event.title}
    />
    <label class="all-day">
      <input type="checkbox" class="checkbox" bind:checked={allDay} />
      {t('calendar.allDay')}
    </label>
    <div class="pair">
      <label class="field">
        {t('calendar.start')}
        <input
          type="date"
          required
          value={startDate}
          onchange={(change) => moveStart(change.currentTarget.value)}
        />
      </label>
      {#if !allDay}
        <label class="field">
          {t('calendar.startTime')}
          <input type="time" required bind:value={startTime} />
        </label>
      {/if}
      <label class="field">
        {t('calendar.end')}
        <input type="date" required min={startDate} bind:value={endDate} />
      </label>
      {#if !allDay}
        <label class="field">
          {t('calendar.endTime')}
          <input type="time" required bind:value={endTime} />
        </label>
      {/if}
    </div>
    {#if complete && reversed}<p class="error" role="alert">{t('calendar.reversed')}</p>{/if}
    <div class="pair">
      <label class="field">
        {t('calendar.calendar')}
        <select bind:value={event.calendarId}>
          {#each calendar.calendars.filter((item) => !item.readOnly) as item (item.id)}
            <option value={item.id}>{accountTitle(account(item.accountId))} · {item.name}</option>
          {/each}
        </select>
      </label>
      <label class="field">
        {t('calendar.reminder')}
        <select bind:value={event.reminderMinutes}>
          <option value={null}>{t('calendar.noReminder')}</option>
          {#each REMINDERS as minutes (minutes)}
            <option value={minutes}>{t('calendar.minutesBefore', { count: minutes })}</option>
          {/each}
        </select>
      </label>
    </div>
    <label class="field">
      {t('calendar.location')}<input type="text" bind:value={event.location} />
    </label>
    <label class="field">
      {t('calendar.guests')}
      <input type="text" inputmode="email" bind:value={event.guests} />
    </label>
    {#if event.guests.trim() && onOwnServer}
      <p class="hint">{t('calendar.noInvitations')}</p>
    {/if}
    <label class="field">
      {t('calendar.description')}<textarea rows="3" bind:value={event.description}></textarea>
    </label>
    <footer>
      {#if event.id !== null}
        <button type="button" class="button text danger" onclick={() => remove(event)}>
          {t('action.delete')}
        </button>
      {/if}
      <span class="space"></span>
      <button type="button" class="button text" onclick={() => edit(undefined)}>
        {t('action.cancel')}
      </button>
      <button type="submit" class="button filled" disabled={!complete || reversed}>
        {t('action.save')}
      </button>
    </footer>
  </form>
</Dialog>

<style>
  .hint {
    color: var(--text-2);
    font-size: 12px;
  }

  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
  }

  h2 {
    color: var(--text-2);
    font-size: 14px;
  }

  .title {
    width: 100%;
    height: 44px;
    margin-top: -8px;
    border: 0;
    border-bottom: 2px solid var(--primary);
    outline: 0;
    background: none;
    font-size: 22px;
  }

  .all-day {
    display: flex;
    align-items: center;
    gap: 10px;
    justify-self: start;
  }

  .pair {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  .error {
    color: var(--danger);
  }

  footer {
    display: flex;
    gap: 8px;
  }

  .space {
    flex: 1;
  }
</style>
