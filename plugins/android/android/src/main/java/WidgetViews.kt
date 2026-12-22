package io.github.deloss_s.almanacc.background

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Build
import android.util.TypedValue
import android.view.View
import android.widget.RemoteViews
import androidx.annotation.RequiresApi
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

    /** Before Android 12 the sizes of the layouts are fixed. */
    protected val wanted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) settings.scale / 100f else 1f

    /** 1 is the size in the layouts. Less than wanted where the widget has no room for it. */
    protected var scale = wanted

    /** The title grows only half as much, to leave the room to the days and the lists. */
    protected val titleScale get() = if (scale > 1) (1 + scale) / 2 else scale

    protected fun views(layout: Int) = RemoteViews(context.packageName, layout).apply {
        if (scale != 1f && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) resize(layout)
    }

    /** The same numbers as in the layouts, times the scale. */
    @RequiresApi(Build.VERSION_CODES.S)
    private fun RemoteViews.resize(layout: Int) = when (layout) {
        R.layout.widget_calendar, R.layout.widget_tasks, R.layout.widget_month_agenda -> {
            size(R.id.bar, null, 40 * titleScale)
            setTextViewTextSize(R.id.title, TypedValue.COMPLEX_UNIT_SP, 16 * titleScale)
            letters(R.id.empty, 13f, TypedValue.COMPLEX_UNIT_SP)
            size(R.id.add, 40 * titleScale, 40 * titleScale)
            size(R.id.add_circle, 26 * titleScale, 26 * titleScale)
            size(R.id.add_sign, 20 * titleScale, 20 * titleScale)
            if (layout == R.layout.widget_calendar) {
                size(R.id.previous, 32 * titleScale, 32 * titleScale)
                size(R.id.next, 32 * titleScale, 32 * titleScale)
            }
            Unit
        }
        R.layout.widget_row_day -> letters(R.id.label, 12f, TypedValue.COMPLEX_UNIT_SP)
        R.layout.widget_row_event -> {
            size(R.id.fill, 4 * scale, 28 * scale)
            letters(R.id.label, 13f, TypedValue.COMPLEX_UNIT_SP)
            letters(R.id.detail, 11f, TypedValue.COMPLEX_UNIT_SP)
        }
        R.layout.widget_row_task -> {
            size(R.id.check, 40 * scale, 42 * scale)
            val space = (9 * scale * context.resources.displayMetrics.density).toInt()
            setViewPadding(R.id.check, space, space, space, space)
            letters(R.id.label, 14f, TypedValue.COMPLEX_UNIT_SP)
            letters(R.id.detail, 11f, TypedValue.COMPLEX_UNIT_SP)
        }
        R.layout.widget_weekday -> letters(R.id.weekday, 11f)
        R.layout.widget_day -> letters(R.id.number, 11f)
        R.layout.widget_cell -> {
            size(R.id.circle, null, 19 * scale)
            size(R.id.mark, 18 * scale, 18 * scale)
            letters(R.id.number, 11f)
        }
        R.layout.widget_chip -> {
            size(R.id.chip, null, 15 * scale)
            letters(R.id.label, 10f)
        }
        R.layout.widget_block -> letters(R.id.label, 10f)
        R.layout.widget_grid -> {
            size(R.id.heads, null, 38 * scale)
            for (part in intArrayOf(R.id.heads, R.id.all_day)) {
                setViewLayoutMargin(part, RemoteViews.MARGIN_START, 30 * scale, TypedValue.COMPLEX_UNIT_DIP)
            }
        }
        R.layout.widget_head -> {
            letters(R.id.weekday, 10f)
            size(R.id.circle, 24 * scale, 24 * scale)
            letters(R.id.number, 14f)
        }
        R.layout.widget_hour -> {
            size(R.id.hour, null, 12 * scale)
            size(R.id.label, 26 * scale, null)
            letters(R.id.label, 9f)
            setViewLayoutMargin(R.id.line, RemoteViews.MARGIN_START, 30 * scale, TypedValue.COMPLEX_UNIT_DIP)
        }
        else -> Unit
    }

    private fun RemoteViews.letters(view: Int, size: Float, unit: Int = TypedValue.COMPLEX_UNIT_DIP) =
        setTextViewTextSize(view, unit, size * scale)

    /** In dp. Null stays as it is. */
    @RequiresApi(Build.VERSION_CODES.S)
    protected fun RemoteViews.size(view: Int, width: Float?, height: Float?) {
        if (width != null) setViewLayoutWidth(view, width, TypedValue.COMPLEX_UNIT_DIP)
        if (height != null) setViewLayoutHeight(view, height, TypedValue.COMPLEX_UNIT_DIP)
    }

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
