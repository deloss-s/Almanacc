package io.github.deloss_s.almanacc.background

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Build
import android.view.View
import android.widget.RemoteViews
import androidx.core.widget.RemoteViewsCompat

/** A color by day and by night. */
internal class Shade(val light: Int, val dark: Int) {
    constructor(light: Long, dark: Long) : this(light.toInt(), dark.toInt())
}

/** Draws with the colors of one widget. */
internal open class WidgetViews(
    protected val context: Context,
    protected val id: Int,
    protected val settings: WidgetSettings,
) {
    protected val surface = Shade(0xffffffff, 0xff000000)
    protected val text = Shade(0xff1f1f1f, 0xffffffff)
    protected val muted = Shade(0xff5f6368, 0xffa8abb0)
    protected val faint = Shade(0xffa8abb0, 0xff6b6e73)
    protected val line = Shade(0xffe3e6ea, 0xff2b2d30)
    protected val accent = Shade(0xff0b57d0, 0xff6c9dff)
    protected val onAccent = Shade(0xffffffff, 0xff00174a)
    protected val alert = Shade(0xffc5221f, 0xffff8a80)

    protected fun views(layout: Int) = RemoteViews(context.packageName, layout)

    private fun RemoteViews.color(view: Int, method: String, shade: Shade) {
        val theme = settings.theme
        if (theme == WidgetSettings.SYSTEM && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // The launcher changes the color by itself when the night begins.
            setColorInt(view, method, shade.light, shade.dark)
            return
        }
        val mode = context.resources.configuration.uiMode and
            android.content.res.Configuration.UI_MODE_NIGHT_MASK
        val night = mode == android.content.res.Configuration.UI_MODE_NIGHT_YES
        val dark = theme == WidgetSettings.DARK || (theme == WidgetSettings.SYSTEM && night)
        setInt(view, method, if (dark) shade.dark else shade.light)
    }

    protected fun RemoteViews.write(view: Int, content: CharSequence, shade: Shade) {
        setTextViewText(view, content)
        color(view, "setTextColor", shade)
    }

    protected fun RemoteViews.paint(view: Int, shade: Shade) {
        setViewVisibility(view, View.VISIBLE)
        color(view, "setColorFilter", shade)
    }

    /** What every widget starts with: its background, its title and the button for something new. */
    protected fun frame(layout: Int, title: String, onTitle: android.app.PendingIntent, new: String) =
        views(layout).apply {
            paint(R.id.surface, surface)
            write(R.id.title, title, text)
            setOnClickPendingIntent(R.id.title, onTitle)
            paint(R.id.add_circle, accent)
            paint(R.id.add_sign, onAccent)
            setOnClickPendingIntent(R.id.add, Widgets.open(context, new))
            removeAllViews(R.id.body)
        }

    /** Shows exactly one of the three: the list, the body or a sentence. */
    protected fun RemoteViews.show(view: Int) {
        for (each in intArrayOf(R.id.list, R.id.body, R.id.empty)) {
            setViewVisibility(each, if (each == view) View.VISIBLE else View.GONE)
        }
    }

    protected fun RemoteViews.say(sentence: Int) {
        show(R.id.empty)
        write(R.id.empty, context.getString(sentence), muted)
    }

    protected fun RemoteViews.fill(rows: List<RemoteViews>, kinds: Int) {
        show(R.id.list)
        val items = RemoteViewsCompat.RemoteCollectionItems.Builder().setViewTypeCount(kinds)
        rows.forEachIndexed { index, row -> items.addItem(index.toLong(), row) }
        RemoteViewsCompat.setRemoteAdapter(context, this, id, R.id.list, items.build())
        setPendingIntentTemplate(R.id.list, Widgets.tapTemplate(context))
    }

    protected fun tap(target: String) = Intent().putExtra(Widgets.OPEN, target)

    protected fun titleOf(title: String) = title.ifBlank { context.getString(R.string.widget_no_title) }

    protected fun nameOf(day: Day): String {
        val date = day.format("EEEMMMd")
        return when (day.number - Day.today().number) {
            0L -> "${context.getString(R.string.widget_today)}, $date"
            1L -> "${context.getString(R.string.widget_tomorrow)}, $date"
            else -> date
        }
    }

    /** One task, with its box. */
    protected fun taskRow(task: Todo, detail: String, overdue: Boolean) =
        views(R.layout.widget_row_task).apply {
            val title = titleOf(task.title)
            write(R.id.label, if (task.completed) struck(title) else title, if (task.completed) faint else text)
            setViewVisibility(R.id.detail, if (detail.isEmpty()) View.GONE else View.VISIBLE)
            write(R.id.detail, detail, if (overdue) alert else muted)
            setImageViewResource(
                R.id.check, if (task.completed) R.drawable.widget_done else R.drawable.widget_open,
            )
            paint(R.id.check, readable(task.list.color))
            setContentDescription(
                R.id.check,
                context.getString(if (task.completed) R.string.widget_reopen else R.string.widget_complete),
            )
            setOnClickFillInIntent(
                R.id.check,
                Intent().putExtra(Widgets.TASK, task.id).putExtra(Widgets.COMPLETED, !task.completed),
            )
            setOnClickFillInIntent(R.id.text, tap(Widgets.target("task", task.id)))
        }

    protected fun struck(text: String): CharSequence = android.text.SpannableString(text).apply {
        setSpan(android.text.style.StrikethroughSpan(), 0, length, 0)
    }

    /** The user's color, made lighter for the black background. */
    protected fun readable(color: Int) = Shade(color, mix(color, Color.WHITE, 0.35f))

    /** Paler, for what is over. */
    protected fun pale(color: Int) =
        Shade(mix(color, surface.light, 0.65f), mix(color, surface.dark, 0.6f))

    protected fun on(color: Int): Shade {
        val channel = { value: Int ->
            val share = value / 255.0
            if (share <= 0.04045) share / 12.92 else Math.pow((share + 0.055) / 1.055, 2.4)
        }
        val luminance = 0.2126 * channel(Color.red(color)) +
            0.7152 * channel(Color.green(color)) + 0.0722 * channel(Color.blue(color))
        val best = if (1.05 / (luminance + 0.05) >= 3) Color.WHITE else 0xff1f1f1f.toInt()
        return Shade(best, best)
    }

    private fun mix(color: Int, other: Int, share: Float): Int {
        val part = { of: (Int) -> Int -> (of(color) * (1 - share) + of(other) * share).toInt() }
        return Color.rgb(part(Color::red), part(Color::green), part(Color::blue))
    }
}

internal class TaskWidgetViews(context: Context, id: Int, settings: WidgetSettings) :
    WidgetViews(context, id, settings) {
    private val today = Day.today()
    private val data by lazy { runCatching { WidgetData.read(context, today, today + 1) } }

    @Suppress("UNUSED_PARAMETER")
    fun build(width: Float, height: Float): RemoteViews {
        val data = data.getOrNull()
        val lists = data?.let { WidgetData.choose(it.lists, settings.lists) }.orEmpty()
        val only = lists.singleOrNull()
        val title = only?.name ?: context.getString(R.string.widget_tasks)
        val views = frame(
            R.layout.widget_tasks, title,
            Widgets.open(context, Widgets.target("tasks", only?.id)), Widgets.target("newTask", only?.id),
        )
        val recent = WidgetPlace.justCompleted(context)
        val tasks = data?.tasks(settings.lists).orEmpty()
            .filter { !it.completed || settings.completed || it.id in recent }
        when {
            data == null -> views.say(R.string.widget_failed)
            data.lists.isEmpty() -> views.say(R.string.widget_no_account)
            lists.isEmpty() && settings.lists != null -> views.say(R.string.widget_gone)
            tasks.isEmpty() -> views.say(R.string.widget_no_tasks)
            else -> {
                val rows = mutableListOf<RemoteViews>()
                for (list in lists) {
                    val own = tasks.filter { it.list === list }
                    if (own.isEmpty()) continue
                    if (only == null) {
                        rows += views(R.layout.widget_row_day).apply {
                            write(R.id.label, list.name, readable(list.color))
                            setOnClickFillInIntent(R.id.label, tap(Widgets.target("tasks", list.id)))
                        }
                    }
                    rows += own.sortedBy { it.completed && it.id !in recent }.map { task ->
                        val due = task.due?.let { if (it == today) context.getString(R.string.widget_today) else it.format("EEEMMMd") }
                        val overdue = !task.completed && task.due != null && task.due < today
                        taskRow(task, listOfNotNull(due, task.notes.ifBlank { null }).joinToString(" · "), overdue)
                    }
                }
                views.fill(rows.take(MOST), 2)
            }
        }
        return views
    }

    private companion object {
        const val MOST = 120
    }
}
