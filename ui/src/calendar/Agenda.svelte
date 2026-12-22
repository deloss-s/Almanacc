<script lang="ts">
  import { app, openMenu } from '../lib/app.svelte'
  import { sameDay, toIso } from '../lib/dates'
  import { formats, t } from '../lib/i18n'
  import { tasksOn } from '../tasks/tasks.svelte'
  import { calendar, calendarOf, eventMenu, isOn, openFrom, timeText } from './calendar.svelte'
  import TaskChip from './TaskChip.svelte'

  let { days }: { days: Date[] } = $props()

  const groups = $derived(
    days
      .map((day) => ({
        day,
        events: calendar.events.filter((event) => isOn(event, day)),
        tasks: app.prefs.tasksInCalendar && !calendar.query ? tasksOn(toIso(day)) : [],
      }))
      .filter((group) => group.events.length + group.tasks.length > 0),
  )
</script>

<div class="agenda">
  {#each groups as { day, events, tasks } (day.getTime())}
    <section>
      <h2 class={{ today: sameDay(day, calendar.now) }}>
        <span class="number">{day.getDate()}</span>
        <span>{formats.weekday(day)}</span>
        {#if calendar.query}<span>{formats.month(day)}</span>{/if}
      </h2>
      <ul>
        {#each events as event (event.id)}
          <li>
            <button
              type="button"
              style:--color={calendarOf(event)?.color}
              onclick={(click) => openFrom(event, click)}
              oncontextmenu={(click) => openMenu(click, eventMenu(event, click))}
            >
              <span class="dot"></span>
              <span class="time">{timeText(event)}</span>
              <span class="title">{event.title}</span>
              <span class="place">{event.location}</span>
            </button>
          </li>
        {/each}
        {#each tasks as task (task.id)}<li class="task"><TaskChip {task} /></li>{/each}
      </ul>
    </section>
  {:else}
    <p class="empty">{t('calendar.empty')}</p>
  {/each}
</div>

<style>
  .agenda {
    height: 100%;
    padding: 0 20px 20px;
    overflow-y: auto;
  }

  section {
    display: grid;
    grid-template-columns: 96px minmax(0, 1fr);
    padding: 10px 0;
    border-top: 1px solid var(--outline-variant);
  }

  h2 {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    align-self: start;
    gap: 0 6px;
    color: var(--text-2);
    font-size: 13px;
  }

  .number {
    display: grid;
    place-items: center;
    min-width: 36px;
    height: 36px;
    border-radius: 18px;
    color: var(--text);
    font-weight: 500;
    font-size: 18px;
  }

  .today .number {
    background: var(--primary);
    color: var(--on-primary);
  }

  button {
    display: grid;
    grid-template-columns: 10px 150px minmax(0, 2fr) minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 36px;
    padding: 0 12px;
    border-radius: 12px;
    text-align: start;
  }

  button:hover {
    background: var(--hover);
  }

  .dot {
    background: var(--color);
  }

  .time,
  .place {
    color: var(--text-2);
  }

  .title {
    font-weight: 600;
  }

  .title,
  .place {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .task {
    padding: 4px;
  }

  @media (max-width: 600px), (max-width: 720px) and (pointer: fine) {
    .agenda {
      padding: 0 12px 88px;
    }

    section {
      grid-template-columns: 48px minmax(0, 1fr);
    }

    h2 {
      flex-direction: column;
    }

    button {
      grid-template-columns: 10px minmax(0, 1fr);
      gap: 0 12px;
      padding: 6px 12px;
    }

    .title {
      grid-row: 1;
      grid-column: 2;
    }

    .time {
      grid-column: 2;
      font-size: 13px;
    }

    .place {
      display: none;
    }
  }
</style>
