package io.github.deloss_s.almanacc.background

import android.content.Context
import android.text.format.DateFormat
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import org.json.JSONArray
import org.json.JSONObject

/** A day of the calendar, counted from 1 January 1970. */
@JvmInline
internal value class Day(val number: Long) : Comparable<Day> {
    override fun compareTo(other: Day) = number.compareTo(other.number)
    operator fun plus(days: Int) = Day(number + days)
    operator fun minus(days: Int) = Day(number - days)

    private fun calendar(zone: TimeZone = UTC): Calendar =
        Calendar.getInstance(zone).apply { timeInMillis = number * MILLIS }

    val month get() = calendar().get(Calendar.MONTH)
    val ofMonth get() = calendar().get(Calendar.DAY_OF_MONTH)

    /** As in `Calendar`: 1 is Sunday. */
    val ofWeek get() = calendar().get(Calendar.DAY_OF_WEEK)

    fun startOfMonth() = this - (ofMonth - 1)
    fun startOfWeek(first: Int) = this - (ofWeek - first + 7) % 7
    fun plusMonths(months: Int): Day {
        val calendar = startOfMonth().calendar()
        calendar.add(Calendar.MONTH, months)
        return Day(calendar.timeInMillis / MILLIS)
    }

    /** The first second of the day where the phone is. */
    fun startSeconds(): Long {
        val day = calendar()
        val local = Calendar.getInstance()
        local.clear()
        local.set(day.get(Calendar.YEAR), day.get(Calendar.MONTH), day.get(Calendar.DAY_OF_MONTH))
        return local.timeInMillis / 1000
    }

    /** The parts of `skeleton`, like `EEEMMMd`, in the order of the user's language. */
    fun format(skeleton: String): String {
        val locale = Locale.getDefault()
        return write(DateFormat.getBestDateTimePattern(locale, skeleton), locale)
    }

    /** With the day of the week, like `Fri, 2026-05-01`. */
    fun dated() = "${format("EEE")}, ${iso()}"

    fun iso() = write("yyyy-MM-dd", Locale.ROOT)

    private fun write(pattern: String, locale: Locale): String {
        val format = SimpleDateFormat(pattern, locale)
        format.timeZone = UTC
        return format.format(Date(number * MILLIS))
    }

    companion object {
        private const val MILLIS = 86_400_000L
        private val UTC: TimeZone = TimeZone.getTimeZone("UTC")

        fun of(seconds: Long): Day {
            val millis = seconds * 1000
            return Day(Math.floorDiv(millis + TimeZone.getDefault().getOffset(millis), MILLIS))
        }

        fun today() = of(now())

        fun parse(iso: String): Day {
            val format = SimpleDateFormat("yyyy-MM-dd", Locale.ROOT)
            format.timeZone = UTC
            return Day(Math.floorDiv(format.parse(iso)!!.time, MILLIS))
        }
    }
}

internal fun now() = System.currentTimeMillis() / 1000

/** A calendar or a task list. */
internal class Source(
    val id: Long,
    val account: String,
    val name: String,
    val color: Int,
    val visible: Boolean,
)

internal class Entry(
    val id: Long,
    val title: String,
    val location: String,
    val color: Int,
    /** Null for a whole day. */
    val start: Long?,
    val end: Long,
    val first: Day,
    val last: Day,
) {
    fun isOn(day: Day) = day in first..last
    fun isPast(now: Long) = if (start == null) last < Day.of(now) else end <= now

    fun time(context: Context, day: Day): String {
        if (start == null || (first < day && last > day)) {
            return context.getString(R.string.widget_all_day)
        }
        val format = DateFormat.getTimeFormat(context)
        val from = if (first < day) "…" else format.format(Date(start * 1000))
        val to = if (last > day) "…" else format.format(Date(end * 1000))
        return "$from – $to"
    }
}

internal class Todo(
    val id: Long,
    val list: Source,
    val title: String,
    val notes: String,
    val due: Day?,
    /** `HH:MM`, or null for the whole day. */
    private val time: String?,
    val completed: Boolean,
) {
    fun time(context: Context): String? {
        val (hours, minutes) = time?.split(":")?.map { it.toInt() } ?: return null
        val at = Calendar.getInstance()
        at.set(Calendar.HOUR_OF_DAY, hours)
        at.set(Calendar.MINUTE, minutes)
        return DateFormat.getTimeFormat(context).format(at.time)
    }

    fun isOverdue(): Boolean {
        val day = due ?: return false
        val today = Day.today()
        val clock = SimpleDateFormat("HH:mm", Locale.ROOT).format(Date())
        return !completed && (day < today || (day == today && time != null && time < clock))
    }
}

/** What the core knows, before a widget chooses from it. */
internal class WidgetData(
    val calendars: List<Source>,
    val lists: List<Source>,
    private val events: JSONArray,
    private val tasks: JSONArray,
) {
    fun events(chosen: Set<Long>?): List<Entry> {
        val shown = choose(calendars, chosen).associateBy { it.id }
        return events.objects().mapNotNull { event ->
            val calendar = shown[event.getLong("calendarId")] ?: return@mapNotNull null
            val time = event.getJSONObject("time")
            val start: Long?
            val end: Long
            val first: Day
            val last: Day
            if (time.getString("kind") == "allDay") {
                start = null
                end = 0
                first = Day.parse(time.getString("startDate"))
                last = Day.parse(time.getString("endDate"))
            } else {
                start = time.getLong("startsAt")
                end = time.getLong("endsAt")
                first = Day.of(start)
                last = Day.of(maxOf(start, end - 1))
            }
            Entry(
                event.getLong("id"), event.getString("title"), event.getString("location"),
                calendar.color, start, end, first, last,
            )
        }
    }

    fun tasks(chosen: Set<Long>?): List<Todo> {
        val shown = choose(lists, chosen).associateBy { it.id }
        return tasks.objects().mapNotNull { task ->
            val list = shown[task.getLong("listId")] ?: return@mapNotNull null
            Todo(
                task.getLong("id"), list, task.getString("title"), task.getString("notes"),
                if (task.isNull("dueDate")) null else Day.parse(task.getString("dueDate")),
                if (task.isNull("dueTime")) null else task.getString("dueTime"),
                task.getBoolean("completed"),
            )
        }
    }

    companion object {
        fun read(context: Context, from: Day, to: Day): WidgetData {
            NativeSync.provideSecrets(SecretStore(context.applicationContext))
            val json = JSONObject(
                NativeSync.readForWidgets(
                    dataDirectory(context), from.startSeconds(), to.startSeconds(), from.iso(), to.iso(),
                )
            )
            val sources = { name: String ->
                json.getJSONArray(name).objects().map {
                    Source(
                        it.getLong("id"), it.getString("account"), it.getString("name"),
                        parseColor(it.getString("color")), it.getBoolean("visible"),
                    )
                }
            }
            return WidgetData(
                sources("calendars"), sources("lists"),
                json.getJSONArray("events"), json.getJSONArray("tasks"),
            )
        }

        /** Without a choice the widget shows what the app shows. */
        fun choose(sources: List<Source>, chosen: Set<Long>?) =
            sources.filter { if (chosen == null) it.visible else it.id in chosen }

        private fun parseColor(text: String) = try {
            android.graphics.Color.parseColor(text)
        } catch (_: IllegalArgumentException) {
            0xff5f6368.toInt()
        }
    }
}

/** The same directory as `app_data_dir` of Tauri. */
internal fun dataDirectory(context: Context): String = context.dataDir.absolutePath

private fun JSONArray.objects() = (0 until length()).map { getJSONObject(it) }
