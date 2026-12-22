package io.github.deloss_s.almanacc.background

import android.content.Context
import android.content.SharedPreferences
import java.util.Calendar
import org.json.JSONArray
import org.json.JSONObject

/** The user's choices for one widget. */
internal data class WidgetSettings(
    val view: String = AGENDA,
    /** Null means the same as in the app. */
    val calendars: Set<Long>? = null,
    val lists: Set<Long>? = null,
    val completed: Boolean = false,
    val theme: String = SYSTEM,
    /** As in `Calendar`, or 0 for the usual one. */
    val weekStart: Int = Calendar.MONDAY,
    /** The size of everything in the widget, in percent. */
    val scale: Int = 100,
) {
    val firstDay get() = if (weekStart == 0) Calendar.getInstance().firstDayOfWeek else weekStart

    fun save(context: Context, id: Int) {
        val json = JSONObject()
            .put("view", view)
            .put("calendars", calendars?.let { JSONArray(it) })
            .put("lists", lists?.let { JSONArray(it) })
            .put("completed", completed)
            .put("theme", theme)
            .put("weekStart", weekStart)
            .put("scale", scale)
        store(context).edit().putString("$id", json.toString()).apply()
    }

    companion object {
        const val AGENDA = "agenda"
        const val DAYS = "days"
        const val WEEK = "week"
        const val MONTH = "month"
        const val SYSTEM = "system"
        const val LIGHT = "light"
        const val DARK = "dark"
        const val SMALLEST = 80
        const val LARGEST = 180

        fun store(context: Context): SharedPreferences =
            context.getSharedPreferences("widgets", Context.MODE_PRIVATE)

        fun load(context: Context, id: Int): WidgetSettings {
            val json = JSONObject(store(context).getString("$id", null) ?: "{}")
            val ids = { name: String ->
                json.optJSONArray(name)?.let { array ->
                    (0 until array.length()).map { array.getLong(it) }.toSet()
                }
            }
            return WidgetSettings(
                json.optString("view", AGENDA), ids("calendars"), ids("lists"),
                json.optBoolean("completed"), json.optString("theme", SYSTEM), json.optInt("weekStart", Calendar.MONDAY),
                json.optInt("scale", 100).coerceIn(SMALLEST, LARGEST),
            )
        }
    }
}

/** Where the user has turned to. After a while the widget is back at today. */
internal object WidgetPlace {
    private const val PATIENCE = 600

    fun get(context: Context, id: Int): Long {
        val (at, value) = WidgetSettings.store(context).getString("$id-place", null)
            ?.split(' ')?.map { it.toLong() } ?: return 0
        return if (now() - at < PATIENCE) value else 0
    }

    /** 0 is today. */
    fun set(context: Context, id: Int, value: Long) =
        WidgetSettings.store(context).edit().putString("$id-place", "${now()} $value").apply()

    /** Tasks that were just completed stay for a while, so that a wrong tap can be taken back. */
    fun justCompleted(context: Context): Set<Long> =
        WidgetSettings.store(context).getStringSet("completed", null).orEmpty()
            .map { it.split(' ') }
            .filter { (_, at) -> now() - at.toLong() < PATIENCE }
            .map { (task, _) -> task.toLong() }.toSet()

    fun noteCompleted(context: Context, task: Long) {
        val all = justCompleted(context).map { "$it ${now()}" } + "$task ${now()}"
        WidgetSettings.store(context).edit().putStringSet("completed", all.toSet()).apply()
    }
}
