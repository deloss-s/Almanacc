<script lang="ts">
  import type { CalendarEvent } from '../lib/api'
  import { account, accountTitle } from '../lib/app.svelte'
  import { atMinutes, fromClock, fromIso, fromSeconds, toClock, toIso, toSeconds } from '../lib/dates'
  import DatePicker from '../lib/DatePicker.svelte'
  import Dialog from '../lib/Dialog.svelte'
  import { t } from '../lib/i18n'
  import TimePicker from '../lib/TimePicker.svelte'
  import { calendar, defaultReminders, edit, remove, save } from './calendar.svelte'
  import ReminderList from './ReminderList.svelte'
  import { followRule } from './repeat'
  import RepeatPicker from './RepeatPicker.svelte'

  let { event }: { event: CalendarEvent } = $props()

  // The form edits a copy, which starts from the event once.
  // svelte-ignore state_referenced_locally
  const { time } = event
  // svelte-ignore state_referenced_locally
  const original = $state.snapshot(event)
  const now = toSeconds(atMinutes(calendar.date, 9 * 60))
  const from = fromSeconds(time.kind === 'timed' ? time.startsAt : now)
  const to = fromSeconds(time.kind === 'timed' ? time.endsAt : now + 3600)

  const onOwnServer = $derived.by(() => {
    const own = calendar.calendars.find((item) => item.id === event.calendarId)
    return own && account(own.accountId)?.kind === 'caldav'
  })

  /** A series stays in its account. */
  const targets = $derived.by(() => {
    const own = calendar.calendars.find((item) => item.id === original.calendarId)
    return calendar.calendars.filter(
      (item) => !item.readOnly && (original.series === null || item.accountId === own?.accountId),
    )
  })

  let allDay = $state(time.kind === 'allDay')

  /** Minutes mean something else for whole days, so each kind has its own. */
  // svelte-ignore state_referenced_locally
  const wanted = event.id === null || event.reminders.length > 0
  // svelte-ignore state_referenced_locally
  let reminders = $state({
    timed: time.kind === 'timed' ? event.reminders : wanted ? defaultReminders(false) : [],
    day: time.kind === 'allDay' ? event.reminders : wanted ? defaultReminders(true) : [],
  })
  let startDate = $state(time.kind === 'allDay' ? time.startDate : toIso(from))
  let endDate = $state(time.kind === 'allDay' ? time.endDate : toIso(to))
  let startTime = $state(toClock(from))
  let endTime = $state(toClock(to))

  const moment = (date: string, clock: string) => toSeconds(fromClock(fromIso(date), clock))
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
    if (value && startDate) event.repeat = followRule(event.repeat, fromIso(startDate), fromIso(value))
    startDate = value
  }

  function onsubmit(submit: SubmitEvent) {
    submit.preventDefault()
    if (!complete || reversed) return
    const changed = {
      ...$state.snapshot(event),
      reminders: allDay ? reminders.day : reminders.timed,
      time: allDay
        ? { kind: 'allDay', startDate, endDate }
        : {
            kind: 'timed',
            startsAt: moment(startDate, startTime),
            endsAt: moment(endDate, endTime),
          },
    } satisfies CalendarEvent
    void save(changed, original)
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
      <div class="field">
        <span>{t('calendar.start')}</span>
        <DatePicker label={t('calendar.start')} value={startDate} onchange={moveStart} />
      </div>
      {#if !allDay}
        <div class="field">
          <span>{t('calendar.startTime')}</span>
          <TimePicker label={t('calendar.startTime')} value={startTime} onchange={(time) => (startTime = time)} />
        </div>
      {/if}
      <div class="field">
        <span>{t('calendar.end')}</span>
        <DatePicker label={t('calendar.end')} value={endDate} onchange={(day) => (endDate = day)} />
      </div>
      {#if !allDay}
        <div class="field">
          <span>{t('calendar.endTime')}</span>
          <TimePicker label={t('calendar.endTime')} value={endTime} onchange={(time) => (endTime = time)} />
        </div>
      {/if}
    </div>
    {#if complete && reversed}<p class="error" role="alert">{t('calendar.reversed')}</p>{/if}
    <RepeatPicker
      rule={event.repeat}
      day={fromIso(startDate)}
      irregular={original.series !== null && original.repeat === ''}
      onchange={(rule) => (event.repeat = rule)}
    />
    <div>
      <label class="field">
        {t('calendar.calendar')}
        <select bind:value={event.calendarId}>
          {#each targets as item (item.id)}
            <option value={item.id}>{accountTitle(account(item.accountId))} · {item.name}</option>
          {/each}
        </select>
      </label>
    </div>
    <div class="field">
      <span>{t('reminder.title')}</span>
      <ReminderList
        isDay={allDay}
        reminders={allDay ? reminders.day : reminders.timed}
        onchange={(changed) => (reminders[allDay ? 'day' : 'timed'] = changed)}
      />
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
        <button type="button" class="button text danger" onclick={() => remove(original)}>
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
