import * as api from "../lib/api";
import {
  account,
  app,
  attempt,
  showSnackbar,
  type CalendarView,
} from "../lib/app.svelte";
import {
  addDays,
  addMonths,
  atMinutes,
  days,
  firstDayOfWeek,
  fromIso,
  fromSeconds,
  MINUTES_PER_DAY,
  minutesOfDay,
  monthDays,
  startOfDay,
  startOfWeek,
  toIso,
  toSeconds,
} from "../lib/dates";
import { textOn } from "../lib/colors";
import { formats, t } from "../lib/i18n";
import type { MenuItem } from "../lib/Menu.svelte";
import { createTask, tasks } from "../tasks/tasks.svelte";
import { followRule } from "./repeat";

export const weekStart = firstDayOfWeek();
const AGENDA_DAYS = 30;

export interface Popover {
  x: number;
  y: number;
  event: api.CalendarEvent;
}

/** What a change of a repeating event concerns. */
export type Scope = "one" | "following" | "all";

export interface Question {
  isDeletion: boolean;
  scopes: Scope[];
  answer: (scope: Scope | undefined) => void;
}

/** The task whose card is open, and where it was clicked. */
export interface TaskPlace {
  x: number;
  y: number;
  id: number;
}

export const calendar = $state({
  date: startOfDay(new Date()),
  now: new Date(),
  calendars: [] as api.Calendar[],
  events: [] as api.CalendarEvent[],
  query: "",
  /** The search field takes the place of the title. */
  searching: false,
  popover: undefined as Popover | undefined,
  task: undefined as TaskPlace | undefined,
  editing: undefined as api.CalendarEvent | undefined,
  question: undefined as Question | undefined,
});

setInterval(() => (calendar.now = new Date()), 30_000);

/** Three days are for phones. An unfolded phone has room for the week. */
export const calendarView = (): CalendarView =>
  app.prefs.calendarView === "threeDays" && !app.narrow
    ? "week"
    : app.prefs.calendarView;

export function visibleDays(): Date[] {
  if (calendar.query.trim())
    return days(addDays(startOfDay(calendar.now), -365), 730);
  return daysFrom(calendar.date);
}

/** The days of the page with this date. */
function daysFrom(date: Date): Date[] {
  switch (calendarView()) {
    case "day":
      return [date];
    case "week":
      return days(startOfWeek(date, weekStart), 7);
    case "threeDays":
      return days(date, 3);
    case "month":
      return monthDays(date, weekStart);
    case "agenda":
      return days(date, AGENDA_DAYS);
  }
}

/** The page on the screen and its neighbours, which wait at the sides. */
export const pages = () =>
  ([-1, 0, 1] as const).map((place) => {
    const shown = daysFrom(place ? shifted(place) : calendar.date);
    return {
      place,
      days: shown,
      key: `${calendarView()} ${toIso(shown[0] ?? calendar.date)}`,
    };
  });

export function title(): string {
  if (calendar.query.trim()) return t("mail.results");
  if (app.prefs.calendarView === "day") return formats.fullDay(calendar.date);
  return formats.month(calendar.date);
}

let request = 0;

export async function refreshCalendar() {
  const current = ++request;
  const shown = calendar.query.trim()
    ? visibleDays()
    : pages().flatMap((page) => page.days);
  const from = shown[0] ?? calendar.date;
  const to = addDays(shown.at(-1) ?? from, 1);
  const [calendars, events] = await Promise.all([
    api.calendars(),
    api.events(toSeconds(from), toSeconds(to), toIso(from), toIso(to)),
  ]);
  if (current !== request) return;
  calendar.calendars = calendars;
  const query = calendar.query.trim().toLowerCase();
  calendar.events = events.filter((event) =>
    `${event.title} ${event.location} ${event.guests}`
      .toLowerCase()
      .includes(query),
  );
}

function shifted(direction: 1 | -1): Date {
  const view = calendarView();
  const steps = { day: 1, threeDays: 3, week: 7, agenda: AGENDA_DAYS };
  return view === "month"
    ? addMonths(calendar.date, direction)
    : addDays(calendar.date, steps[view] * direction);
}

export const move = (direction: 1 | -1) =>
  void (calendar.date = shifted(direction));

/** Shows fewer days (1) or more (-1), around `day`. Returns false at the end. */
export function stepView(direction: 1 | -1, day: string | undefined): boolean {
  const views: CalendarView[] = app.narrow
    ? ["month", "week", "threeDays", "day"]
    : ["month", "week", "day"];
  const index = views.indexOf(calendarView());
  const next = index < 0 ? undefined : views[index + direction];
  if (!next) return false;
  if (day && direction > 0) calendar.date = fromIso(day);
  app.prefs.calendarView = next;
  return true;
}

export const goToday = () => (calendar.date = startOfDay(new Date()));

export function openDay(day: Date, view: CalendarView = "day") {
  calendar.date = startOfDay(day);
  app.prefs.calendarView = view;
}

export const calendarOf = (event: api.CalendarEvent) =>
  calendar.calendars.find((item) => item.id === event.calendarId);

export const canEdit = (event: api.CalendarEvent) =>
  !calendarOf(event)?.readOnly;

/** Whether an event touches a day. */
export function isOn(event: api.CalendarEvent, day: Date): boolean {
  if (event.time.kind === "allDay") {
    const iso = toIso(day);
    return event.time.startDate <= iso && iso <= event.time.endDate;
  }
  const from = toSeconds(day);
  const { startsAt, endsAt } = event.time;
  return (
    startsAt < toSeconds(addDays(day, 1)) && (endsAt > from || startsAt >= from)
  );
}

/** The events by day. Months and their neighbours have many cells, and each asks for its own. */
const byDay = $derived.by(() => {
  const found = new Map<string, api.CalendarEvent[]>();
  const shown = calendar.query.trim()
    ? visibleDays()
    : pages().flatMap((page) => page.days);
  const [first, last] = [shown[0], shown.at(-1)];
  if (!first || !last) return found;
  for (const event of calendar.events) {
    const begin =
      event.time.kind === "allDay"
        ? fromIso(event.time.startDate)
        : startOfDay(fromSeconds(event.time.startsAt));
    let day = begin < first ? first : begin;
    for (; day <= last && isOn(event, day); day = addDays(day, 1)) {
      const iso = toIso(day);
      const others = found.get(iso);
      if (others) others.push(event);
      else found.set(iso, [event]);
    }
  }
  return found;
});

export const eventsOn = (day: Date) => byDay.get(toIso(day)) ?? [];

/** The part of a timed event on a day, in minutes. */
export function minutesOn(
  time: { startsAt: number; endsAt: number },
  day: Date,
) {
  const start = fromSeconds(time.startsAt);
  const end = fromSeconds(time.endsAt);
  return {
    start: start < day ? 0 : minutesOfDay(start),
    end: end >= addDays(day, 1) ? MINUTES_PER_DAY : minutesOfDay(end),
  };
}

export function timeText(event: api.CalendarEvent, long = false): string {
  if (event.time.kind === "allDay") {
    const { startDate, endDate } = event.time;
    if (!long) return t("calendar.allDay");
    const start = formats.fullDay(fromIso(startDate));
    return startDate === endDate
      ? start
      : `${start} – ${formats.fullDay(fromIso(endDate))}`;
  }
  const start = fromSeconds(event.time.startsAt);
  const end = fromSeconds(event.time.endsAt);
  const times = `${formats.time(start)} – ${formats.time(end)}`;
  return long ? `${formats.fullDay(start)}, ${times}` : times;
}

export function shiftDays(
  event: api.CalendarEvent,
  count: number,
): api.CalendarEvent {
  const { time } = event;
  if (time.kind === "allDay") {
    const shift = (iso: string) => toIso(addDays(fromIso(iso), count));
    return {
      ...event,
      time: {
        ...time,
        startDate: shift(time.startDate),
        endDate: shift(time.endDate),
      },
    };
  }
  const start = fromSeconds(time.startsAt);
  const startsAt = toSeconds(
    atMinutes(addDays(startOfDay(start), count), minutesOfDay(start)),
  );
  return {
    ...event,
    time: { ...time, startsAt, endsAt: startsAt + time.endsAt - time.startsAt },
  };
}

export const defaultReminders = (isDay: boolean): number[] => [
  ...(isDay ? app.prefs.dayReminders : app.prefs.timedReminders),
];

/** Changes the reminders of an event. Its card stays open, unless all dates of a series are replaced. */
export async function setReminders(
  event: api.CalendarEvent,
  reminders: number[],
) {
  const before = $state.snapshot(event);
  event.reminders = reminders;
  if (event.id === null) return;
  const scope = await commit($state.snapshot(event), before);
  if (!scope) event.reminders = before.reminders;
  else if (scope !== "one") calendar.popover = undefined;
  await attempt(refreshCalendar);
}

export function newEvent(time?: api.EventTime): api.CalendarEvent | undefined {
  const target = calendar.calendars.find(
    (item) =>
      !item.readOnly &&
      item.visible &&
      account(item.accountId)?.calendarsVisible,
  );
  const writable = target ?? calendar.calendars.find((item) => !item.readOnly);
  if (!writable) return;
  // The next full hour, on the day that is open.
  const start = atMinutes(calendar.date, (new Date().getHours() + 1) * 60);
  return {
    id: null,
    calendarId: writable.id,
    title: "",
    time: time ?? {
      kind: "timed",
      startsAt: toSeconds(start),
      endsAt: toSeconds(start) + 3600,
    },
    location: "",
    description: "",
    guests: "",
    reminders: defaultReminders(time?.kind === "allDay"),
    series: null,
    repeat: "",
  };
}

export function edit(event: api.CalendarEvent | undefined) {
  calendar.popover = undefined;
  app.drawerOpen = false;
  calendar.editing = event && structuredClone($state.snapshot(event));
}

/** The first day of an event. */
export const dayOf = (event: api.CalendarEvent) =>
  event.time.kind === "allDay"
    ? fromIso(event.time.startDate)
    : startOfDay(fromSeconds(event.time.startsAt));

function ask(scopes: Scope[], isDeletion = false): Promise<Scope | undefined> {
  calendar.question?.answer(undefined);
  return new Promise((resolve) => {
    const answer = (scope: Scope | undefined) => {
      calendar.question = undefined;
      resolve(scope);
    };
    calendar.question = { scopes, isDeletion, answer };
  });
}

/** Saves an event. For a date of a series the user says what the change concerns. */
async function commit(
  event: api.CalendarEvent,
  before: api.CalendarEvent,
): Promise<Scope | undefined> {
  const isSeries = event.id !== null && event.series !== null;
  let scope: Scope | undefined = "one";
  let newRule = event.repeat !== "";
  if (isSeries) {
    if (JSON.stringify(event) === JSON.stringify(before)) return "one";
    newRule =
      event.repeat !== followRule(before.repeat, dayOf(before), dayOf(event));
    // Only a whole series can move, and one date alone has no rule.
    if (event.calendarId !== before.calendarId) scope = await ask(["all"]);
    else if (newRule) scope = await ask(["following", "all"]);
    else scope = await ask(["one", "following", "all"]);
    if (!scope) return undefined;
  } else if (event.repeat) scope = "all";
  const saved = await attempt(() =>
    scope === "one"
      ? api.saveEvent(event)
      : api.saveSeries(event, scope === "following", newRule),
  );
  return saved ? scope : undefined;
}

/** `before` is the event as it was opened. Returns what was saved, or nothing. */
export async function save(
  event: api.CalendarEvent,
  before: api.CalendarEvent = event,
): Promise<Scope | undefined> {
  const plain = $state.snapshot(event);
  const title = plain.title.trim() || t("calendar.noTitle");
  const scope = await commit({ ...plain, title }, $state.snapshot(before));
  if (!scope) return undefined;
  calendar.popover = undefined;
  calendar.editing = undefined;
  await attempt(refreshCalendar);
  return scope;
}

/** Brings an event back as it was, without questions. */
const restore = (event: api.CalendarEvent) =>
  attempt(async () => {
    await api.saveEvent(event);
    await refreshCalendar();
  });

/** Saves a moved or resized event and offers to undo it. */
export async function reschedule(
  before: api.CalendarEvent,
  moved: api.CalendarEvent,
) {
  const repeat = followRule(before.repeat, dayOf(before), dayOf(moved));
  const after = { ...moved, repeat };
  // Show the new place at once. A failure loads the old state again.
  calendar.events = calendar.events.map((event) =>
    event.id === after.id ? after : event,
  );
  const scope = await save(after, before);
  if (!scope) return refreshCalendar();
  showSnackbar({
    text: t("calendar.moved", { time: timeText(after, true) }),
    ...(scope === "one" && {
      action: { label: t("action.undo"), run: () => restore(before) },
    }),
  });
}

export async function remove(event: api.CalendarEvent) {
  const { id } = event;
  if (id === null) return;
  const copy = $state.snapshot(event);
  const scope = copy.series
    ? await ask(["one", "following", "all"], true)
    : "one";
  if (!scope) return;
  await attempt(async () => {
    let undo: () => Promise<unknown>;
    if (scope === "one") {
      await api.deleteEvent(id);
      undo = () => restore(copy);
    } else {
      const change = await api.deleteSeries(id, scope === "following");
      undo = () =>
        attempt(async () => {
          const isBack = await api.undoSeries(change);
          await refreshCalendar();
          if (!isBack) showSnackbar({ text: t("series.tooLate") });
        });
    }
    calendar.popover = undefined;
    calendar.editing = undefined;
    await refreshCalendar();
    showSnackbar({
      text: t(scope === "one" ? "calendar.deleted" : "series.deleted"),
      action: { label: t("action.undo"), run: undo },
    });
  });
}

export function openPopover(
  event: api.CalendarEvent,
  at: { clientX: number; clientY: number },
) {
  calendar.popover = {
    x: at.clientX,
    y: at.clientY,
    event: $state.snapshot(event),
  };
}

/** Colors of an event as CSS. Events in the past are paler. */
export function colorsOf(event: api.CalendarEvent): string {
  const color = calendarOf(event)?.color ?? "#5f6368";
  return `--color: ${color}; --on-color: ${textOn(color)}`;
}

export const isPast = (event: api.CalendarEvent) =>
  event.time.kind === "allDay"
    ? event.time.endDate < toIso(calendar.now)
    : event.time.endsAt <= toSeconds(calendar.now);

export function openTask(task: api.Task, click: MouseEvent) {
  if (task.id === null) return;
  const box = (click.currentTarget as HTMLElement).getBoundingClientRect();
  const at =
    click.detail === 0
      ? { x: box.right, y: box.top }
      : { x: click.clientX, y: click.clientY };
  calendar.task = { ...at, id: task.id };
}

/** Lets the user choose between an event and a task, if there is a list for one. */
export function create(click: MouseEvent) {
  if (tasks.lists.length === 0) {
    edit(newEvent());
    return;
  }
  const box = (click.currentTarget as HTMLElement).getBoundingClientRect();
  app.menu = {
    x: box.left,
    y: box.bottom + 4,
    items: [
      {
        icon: "calendar",
        label: t("calendar.one"),
        run: () => edit(newEvent()),
      },
      {
        icon: "tasks",
        label: t("tasks.one"),
        run: () => createTask(toIso(calendar.date)),
      },
    ],
  };
}

export function eventMenu(
  event: api.CalendarEvent,
  at: { clientX: number; clientY: number },
): MenuItem[] {
  const items: MenuItem[] = [
    {
      icon: "calendar",
      label: t("action.open"),
      run: () => openPopover(event, at),
    },
  ];
  if (canEdit(event))
    items.push(
      { icon: "edit", label: t("action.edit"), run: () => edit(event) },
      {
        icon: "copy",
        label: t("action.duplicate"),
        run: () => edit({ ...event, id: null, series: null, repeat: "" }),
      },
      { icon: "trash", label: t("action.delete"), run: () => remove(event) },
    );
  return items;
}

/** The menu of an empty place. */
export function placeMenu(time: api.EventTime, day: Date): MenuItem[] {
  const items: MenuItem[] = [
    {
      icon: "calendar",
      label: t("calendar.new"),
      run: () => edit(newEvent(time)),
    },
  ];
  if (tasks.lists.length > 0)
    items.push({
      icon: "tasks",
      label: t("tasks.new"),
      run: () => createTask(toIso(day)),
    });
  return items;
}

/** Opens an event from its button. The keyboard gives no position, so take the button's. */
export function openFrom(event: api.CalendarEvent, click: MouseEvent) {
  const box = (click.currentTarget as HTMLElement).getBoundingClientRect();
  openPopover(
    event,
    click.detail === 0 ? { clientX: box.right, clientY: box.top } : click,
  );
}
