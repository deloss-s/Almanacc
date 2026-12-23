package io.github.deloss_s.almanacc.background

import android.content.Context
import android.os.Build
import android.text.format.DateFormat
import android.util.TypedValue
import android.view.View
import android.widget.RemoteViews
import androidx.annotation.RequiresApi
import java.util.Calendar
import java.util.Date

private const val AHEAD = 61
private const val MOST_ROWS = 100

/** Above and below the content, in dp. */
private const val EDGES = 16f

internal class CalendarWidgetViews(context: Context, id: Int, settings: WidgetSettings) :
    WidgetViews(context, id, settings) {
    private val today = Day.today()
    private val now = now()
    private val place = WidgetPlace.get(context, id)

    // Heights in dp, as in the layouts.
    private val titleHeight get() = 40 * titleScale
    private val headsHeight get() = 38 * scale
    private val hoursWidth get() = 30 * scale
    private val chipHeight get() = 15 * scale + 1
    private val lowest get() = 13 * scale

    /** The largest scale, up to the wanted one, that keeps `rest` free beside parts of this height. */
    private fun fit(parts: Float, room: Float, rest: Float = 0f) =
        if (wanted <= 1f) wanted else minOf(wanted, maxOf(1f, (room - rest) / parts))

    private inner class Loaded(from: Day, to: Day) {
        val data = WidgetData.read(context, from, to)
        val events = data.events(settings.calendars)
        val tasks = data.tasks(settings.lists).filter { it.due != null }

        /** The sentence that takes the place of everything, if there is nothing to choose from. */
        val problem = when {
            data.calendars.isEmpty() && data.lists.isEmpty() -> R.string.widget_no_account
            settings.calendars?.isNotEmpty() == true && settings.lists.isNullOrEmpty() &&
                WidgetData.choose(data.calendars, settings.calendars).isEmpty() -> R.string.widget_gone
            else -> null
        }

        fun eventsOn(day: Day) = events.filter { it.isOn(day) }.sortedBy { it.start ?: 0 }
        fun tasksOn(day: Day) = tasks.filter { it.due == day }
    }

    private fun load(from: Day, to: Day) = runCatching { Loaded(from, to) }

    // The month and what comes next.

    private val selected = if (place == 0L) today else Day(place)
    private val month = selected.startOfMonth()
    private val firstWeek = month.startOfWeek(settings.firstDay)
    private val both by lazy { load(firstWeek, maxOf(month + 38, selected + AHEAD)) }

    fun monthAndAgenda(width: Float, height: Float): RemoteViews {
        scale = wanted
        val views = frame(
            R.layout.widget_month_agenda, selected.iso(),
            Widgets.open(context, Widgets.target("day", day = selected)),
            Widgets.target("newEvent", day = selected),
        )
        // A date is about 84 dp wide at 16 sp. Beside the month and the button it must stay whole.
        val room = (width - 36) / 2 - 40 * titleScale - 8
        val largest = 16 * room / 84 / context.resources.configuration.fontScale
        val letters = minOf(16 * titleScale, maxOf(10f, largest))
        views.setTextViewTextSize(R.id.title, TypedValue.COMPLEX_UNIT_SP, letters)
        val loaded = both.getOrNull()
        views.removeAllViews(R.id.month)
        // The month has only half of the widget. Its numbers grow until they fill their cells.
        val weeks = weeksOf(month).size
        val across = (width - 36) / 2
        scale = minOf(fit(17f + weeks * 20, height - EDGES), fit(7 * 18f, across))
        markSize = minOf(20 * scale, across / 7, (height - EDGES - 17 * scale) / weeks)
        views.addView(R.id.month, weekdays())
        var week = firstWeek
        while (week < month.plusMonths(1)) {
            val row = views(R.layout.widget_week)
            for (index in 0 until 7) row.addView(R.id.week, smallDay(week + index, loaded))
            views.addView(R.id.month, row)
            week += 7
        }
        scale = wanted
        views.agenda(loaded, selected, isSmall = true)
        return views
    }

    /** The first days of all weeks that a month touches. */
    private fun weeksOf(month: Day) = generateSequence(month.startOfWeek(settings.firstDay)) { it + 7 }
        .takeWhile { it < month.plusMonths(1) }.toList()

    private fun weekdays() = views(R.layout.widget_weekdays).apply {
        for (index in 0 until 7) {
            val day = firstWeek + index
            addView(R.id.week, views(R.layout.widget_weekday).apply {
                write(R.id.weekday, day.format("EEEEE"), dayShade(day))
            })
        }
    }

    private fun dayShade(day: Day) = if (day.ofWeek == Calendar.SUNDAY) alert else muted

    /** The square behind the chosen day of the small month. */
    private var markSize = 20f

    private fun smallDay(day: Day, loaded: Loaded?) = views(R.layout.widget_day).apply {
        if (scale != 1f && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) size(R.id.mark, markSize, markSize)
        // Like a page of a paper calendar: other months are left out.
        if (day.month != month.month) return@apply
        val number = day.ofMonth.toString()
        when (day) {
            selected -> {
                paint(R.id.mark, text)
                write(R.id.number, number, surface)
            }
            today -> write(R.id.number, number, accent)
            else -> write(R.id.number, number, if (day.ofWeek == Calendar.SUNDAY) alert else text)
        }
        val busy = loaded != null && (loaded.events.any { it.isOn(day) } || loaded.tasks.any { it.due == day && !it.completed })
        if (busy) paint(R.id.dot, accent)
        setContentDescription(R.id.day, day.dated())
        setOnClickPendingIntent(R.id.day, Widgets.turn(context, id, if (day == today) 0 else day.number))
    }

    private fun RemoteViews.agenda(loaded: Loaded?, from: Day, isSmall: Boolean) {
        val problem = if (loaded == null) R.string.widget_failed else loaded.problem
        if (loaded == null || problem != null) return say(problem ?: R.string.widget_failed)
        val rows = mutableListOf<RemoteViews>()
        for (number in 0 until AHEAD) {
            val day = from + number
            val events = loaded.eventsOn(day).filter { day != today || !it.isPast(now) }
            val tasks = loaded.tasksOn(day).filter { !it.completed || it.id in recent }
            val isTitled = isSmall && number == 0
            if (events.isEmpty() && tasks.isEmpty()) {
                if (isTitled) rows += note(if (day == today) R.string.widget_nothing_today else R.string.widget_nothing)
                continue
            }
            // The title has the first day already.
            if (number > 0) rows += views(R.layout.widget_row_day).apply {
                write(R.id.label, nameOf(day), if (day == today) accent else muted)
                setOnClickFillInIntent(R.id.label, tap(Widgets.target("day", day = day)))
            }
            events.mapTo(rows) { eventRow(it, day) }
            tasks.mapTo(rows) { taskRow(it, listOfNotNull(it.time(context), it.list.name).joinToString(" · "), false) }
            if (rows.size >= MOST_ROWS) break
        }
        if (rows.isEmpty()) say(R.string.widget_nothing_soon)
        else if (isSmall && rows.size == 1 && loaded.eventsOn(from).isEmpty() && loaded.tasksOn(from).isEmpty()) {
            say(if (from == today) R.string.widget_nothing_today else R.string.widget_nothing)
        } else fill(rows, 3)
    }

    private val recent = WidgetPlace.justCompleted(context)

    private fun note(sentence: Int) = views(R.layout.widget_row_day).apply {
        write(R.id.label, context.getString(sentence), muted)
    }

    private fun eventRow(event: Entry, day: Day) = views(R.layout.widget_row_event).apply {
        paint(R.id.fill, readable(event.color))
        write(R.id.label, titleOf(event.title), text)
        val detail = listOf(event.time(context, day), event.location).filter { it.isNotBlank() }
        write(R.id.detail, detail.joinToString(" · "), muted)
        setOnClickFillInIntent(R.id.row, tap(Widgets.target("event", event.id, day)))
    }

    // The large one.

    private val view = when (settings.view) {
        WidgetSettings.DAYS, WidgetSettings.WEEK ->
            // Before Android 12 a widget cannot put anything at an exact place.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) settings.view else WidgetSettings.AGENDA
        else -> settings.view
    }
    private val count = if (view == WidgetSettings.DAYS) 3 else 7
    private val first = when (view) {
        WidgetSettings.DAYS -> today + place.toInt() * 3
        WidgetSettings.WEEK -> today.startOfWeek(settings.firstDay) + place.toInt() * 7
        WidgetSettings.MONTH -> today.plusMonths(place.toInt())
        else -> today
    }
    private val shown by lazy {
        when (view) {
            WidgetSettings.MONTH -> first.startOfWeek(settings.firstDay).let { load(it, it + 42) }
            WidgetSettings.AGENDA -> load(first, first + AHEAD)
            else -> load(first, first + count)
        }
    }

    fun large(width: Float, height: Float): RemoteViews {
        val isAgenda = view == WidgetSettings.AGENDA
        scale = when (view) {
            WidgetSettings.AGENDA -> wanted
            // Each week keeps a line for events. Half of the title does not grow.
            WidgetSettings.MONTH -> weeksOf(first).size.let { fit(38f + it * 34, height - EDGES, 20f + it * 4) }
            // The title, the days, the lines above and the edge of the hours. The hours keep the rest.
            else -> fit(70f + chipsRoom(height) * 16, height - EDGES, 100f)
        }
        val title = if (isAgenda) nameOf(today) else first.format("MMMMyyyy")
        val views = frame(
            R.layout.widget_calendar, title,
            if (place == 0L) Widgets.open(context, Widgets.target("day", day = today))
            else Widgets.turn(context, id, 0),
            Widgets.target("newEvent", day = if (place == 0L) today else first),
        )
        for ((button, step) in listOf(R.id.previous to -1, R.id.next to 1)) {
            views.setViewVisibility(button, if (isAgenda) View.GONE else View.VISIBLE)
            if (isAgenda) continue
            views.paint(button, muted)
            views.setOnClickPendingIntent(button, Widgets.turn(context, id, place + step))
        }
        val loaded = shown.getOrNull()
        val problem = if (loaded == null) R.string.widget_failed else loaded.problem
        when {
            loaded == null || problem != null -> views.say(problem ?: R.string.widget_failed)
            isAgenda -> views.agenda(loaded, today, isSmall = false)
            view == WidgetSettings.MONTH -> views.largeMonth(loaded, height)
            // Too low for the hours.
            height < 150 -> views.agenda(loaded, first, isSmall = false)
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> views.hours(loaded, width, height)
        }
        return views
    }

    private fun RemoteViews.largeMonth(loaded: Loaded, height: Float) {
        show(R.id.body)
        val start = first.startOfWeek(settings.firstDay)
        val weeks = weeksOf(first)
        addView(R.id.body, views(R.layout.widget_weekdays).apply {
            for (index in 0 until 7) addView(R.id.week, views(R.layout.widget_weekday).apply {
                write(R.id.weekday, (start + index).format("EEEEE"), dayShade(start + index))
            })
        })
        val cell = (height - EDGES - titleHeight - 18 * scale) / weeks.size
        val room = ((cell - 2 - 19 * scale) / chipHeight).toInt().coerceIn(0, 5)
        for (week in weeks) {
            val row = views(R.layout.widget_week)
            for (index in 0 until 7) row.addView(R.id.week, largeDay(week + index, loaded, room))
            addView(R.id.body, row)
        }
    }

    private fun largeDay(day: Day, loaded: Loaded, room: Int) = views(R.layout.widget_cell).apply {
        paint(R.id.line, line)
        val number = day.ofMonth.toString()
        when {
            day == today -> {
                paint(R.id.mark, accent)
                write(R.id.number, number, onAccent)
            }
            day.month != first.month -> write(R.id.number, number, faint)
            else -> write(R.id.number, number, if (day.ofWeek == Calendar.SUNDAY) alert else text)
        }
        setContentDescription(R.id.number, day.dated())
        setOnClickPendingIntent(R.id.day, Widgets.open(context, Widgets.target("day", day = day)))
        addChips(day, loaded.eventsOn(day), loaded.tasksOn(day), room)
    }

    /** As many as fit. The last line tells how many are missing. */
    private fun RemoteViews.addChips(day: Day, events: List<Entry>, tasks: List<Todo>, room: Int) {
        val total = events.size + tasks.size
        val fits = if (total > room) maxOf(0, room - 1) else total
        val chips = events.map { { eventChip(it, day) } } + tasks.map { { taskChip(it) } }
        chips.take(fits).forEach { addView(R.id.chips, it()) }
        if (total > fits && room > 0) {
            addView(R.id.chips, views(R.layout.widget_chip).apply {
                setViewVisibility(R.id.fill, View.INVISIBLE)
                write(R.id.label, "+${total - fits}", muted)
            })
        }
    }

    private fun eventChip(event: Entry, day: Day) = views(R.layout.widget_chip).apply {
        val past = event.isPast(now)
        paint(R.id.fill, if (past) pale(event.color) else Shade(event.color, event.color))
        write(R.id.label, titleOf(event.title), if (past) text else on(event.color))
        setOnClickPendingIntent(R.id.chip, Widgets.open(context, Widgets.target("event", event.id, day)))
    }

    private fun taskChip(task: Todo) = views(R.layout.widget_chip).apply {
        paint(R.id.fill, readable(task.list.color))
        paint(R.id.inside, surface)
        val title = titleOf(task.title)
        write(
            R.id.label,
            if (task.completed) struck(title) else "○ $title",
            if (task.completed) faint else text,
        )
        setOnClickPendingIntent(R.id.chip, Widgets.open(context, Widgets.target("task", task.id)))
    }

    /** Places an event beside others at the same time. */
    private class Placed(val event: Entry, val from: Float, val to: Float) {
        var column = 0
        var columns = 1
    }

    private fun placed(day: Day, events: List<Entry>, shortest: Float): List<Placed> {
        val start = day.startSeconds()
        val all = events.filter { it.start != null && !it.isWholeDay(day) }.map {
            val from = maxOf(0f, (it.start!! - start) / 3600f)
            Placed(it, from, minOf(24f, maxOf(from + shortest, (it.end - start) / 3600f)))
        }.sortedBy { it.from }
        var group = mutableListOf<Placed>()
        var until = 0f
        fun close() = group.forEach { each -> each.columns = group.maxOf { it.column } + 1 }
        for (item in all) {
            if (item.from >= until) {
                close()
                group = mutableListOf()
            }
            val taken = group.filter { it.to > item.from }.map { it.column }
            item.column = generateSequence(0) { it + 1 }.first { it !in taken }
            group += item
            until = maxOf(until, item.to)
        }
        close()
        return all
    }

    private fun Entry.isWholeDay(day: Day) = start == null || (first < day && last > day)

    private fun chipsRoom(height: Float) = if (height < 260) 1 else 3

    @RequiresApi(Build.VERSION_CODES.S)
    private fun RemoteViews.hours(loaded: Loaded, width: Float, height: Float) {
        show(R.id.body)
        val days = (0 until count).map { first + it }
        val columns = { shortest: Float -> days.map { placed(it, loaded.eventsOn(it), shortest) } }
        val whole = days.map { day -> loaded.eventsOn(day).filter { it.isWholeDay(day) } }
        val tasks = days.map { loaded.tasksOn(it) }
        val room = chipsRoom(height)
        val lines = days.indices.maxOf { minOf(room, whole[it].size + tasks[it].size) }

        // The whole day does not fit, so the widget shows the hours with something in them.
        val all = columns(0f).flatten()
        val begin = minOf(8, all.minOfOrNull { it.from.toInt() } ?: 8)
        val end = maxOf(20, all.maxOfOrNull { Math.ceil(it.to.toDouble()).toInt() } ?: 20)
        val space = height - EDGES - titleHeight - headsHeight - lines * chipHeight - 12 * scale
        val hour = space / (end - begin)
        // Short events stay high enough for their title.
        val timed = columns(lowest / hour)
        val column = (width - 20 - hoursWidth) / count

        val grid = views(R.layout.widget_grid)
        for ((index, day) in days.withIndex()) {
            grid.addView(R.id.heads, views(R.layout.widget_head).apply {
                write(R.id.weekday, day.format("EEE").uppercase(), if (day == today) accent else dayShade(day))
                if (day == today) paint(R.id.mark, accent)
                write(R.id.number, day.ofMonth.toString(), if (day == today) onAccent else text)
                setOnClickPendingIntent(R.id.day, Widgets.open(context, Widgets.target("day", day = day)))
            })
            grid.addView(R.id.all_day, views(R.layout.widget_column).apply {
                addChips(day, whole[index], tasks[index], room)
            })
        }
        // Labels need 14 dp.
        val step = Math.ceil(14.0 * scale / hour).toInt().coerceIn(1, 6)
        for (number in begin..end) {
            if ((number - begin) % step != 0) continue
            grid.addView(R.id.area, views(R.layout.widget_hour).apply {
                write(R.id.label, hourLabel(number), muted)
                paint(R.id.line, line)
                place(R.id.hour, 0f, (number - begin) * hour)
            })
        }
        for ((index, day) in days.withIndex()) {
            for (item in timed[index]) {
                val part = (column - 2) / item.columns
                val tall = (item.to - item.from) * hour - 1
                grid.addView(R.id.area, views(R.layout.widget_block).apply {
                    val event = item.event
                    val past = event.isPast(now)
                    paint(R.id.fill, if (past) pale(event.color) else Shade(event.color, event.color))
                    write(R.id.label, titleOf(event.title), if (past) text else on(event.color))
                    setInt(R.id.label, "setMaxLines", (tall / (12 * scale)).toInt().coerceAtLeast(1))
                    place(
                        R.id.block, hoursWidth + index * column + 1 + item.column * part,
                        (item.from - begin) * hour + 6 * scale,
                    )
                    size(R.id.block, part - 1, tall)
                    setContentDescription(R.id.block, "${titleOf(event.title)}, ${event.time(context, day)}")
                    setOnClickPendingIntent(
                        R.id.block, Widgets.open(context, Widgets.target("event", event.id, day)),
                    )
                })
            }
        }
        if (today in days.first()..days.last()) {
            val time = (now - today.startSeconds()) / 3600f
            if (time >= begin && time <= end) grid.addView(R.id.area, views(R.layout.widget_block).apply {
                paint(R.id.fill, alert)
                place(
                    R.id.block, hoursWidth + (today.number - first.number) * column, (time - begin) * hour + 6 * scale - 1,
                )
                size(R.id.block, column, 2f)
            })
        }
        addView(R.id.body, grid)
    }

    private fun hourLabel(hour: Int): String {
        if (DateFormat.is24HourFormat(context)) return "%02d".format(hour % 24)
        val time = Date((today.startSeconds() + (hour % 24) * 3600L) * 1000)
        return DateFormat.format("h a", time).toString()
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun RemoteViews.place(view: Int, left: Float, top: Float) {
        setViewLayoutMargin(view, RemoteViews.MARGIN_START, left, TypedValue.COMPLEX_UNIT_DIP)
        setViewLayoutMargin(view, RemoteViews.MARGIN_TOP, top, TypedValue.COMPLEX_UNIT_DIP)
    }
}
