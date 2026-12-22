package io.github.deloss_s.almanacc.background

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.util.SizeF
import android.widget.RemoteViews
import java.util.concurrent.Executors
import org.json.JSONObject

/** Everything that the widgets have in common. */
internal object Widgets {
    private const val TAG = "AlmanaccWidgets"
    const val OPEN = "io.github.deloss_s.almanacc.OPEN"
    const val REFRESH = "io.github.deloss_s.almanacc.REFRESH_WIDGETS"
    const val TURN = "io.github.deloss_s.almanacc.TURN_WIDGET"
    const val PLACE = "place"
    const val TASK = "task"
    const val COMPLETED = "completed"

    private val kinds =
        listOf(MonthAgendaWidget::class.java, CalendarWidget::class.java, TasksWidget::class.java)
    private val worker = Executors.newSingleThreadExecutor()

    /** Works away from the main thread, one piece after another. */
    fun run(after: () -> Unit = {}, work: () -> Unit) = worker.execute {
        try {
            work()
        } catch (error: Exception) {
            Log.w(TAG, "A widget could not be updated", error)
        } finally {
            after()
        }
    }

    fun refreshSoon(context: Context) {
        val application = context.applicationContext
        run { refresh(application) }
    }

    fun refresh(context: Context) {
        val manager = AppWidgetManager.getInstance(context) ?: return
        var any = false
        for (kind in kinds) {
            for (id in manager.getAppWidgetIds(ComponentName(context, kind))) {
                any = true
                update(context, manager, id)
            }
        }
        if (any) wakeAtMidnight(context)
    }

    fun update(context: Context, manager: AppWidgetManager, id: Int) {
        val kind = manager.getAppWidgetInfo(id)?.provider?.className ?: return
        val settings = WidgetSettings.load(context, id)
        val build: (Float, Float) -> RemoteViews = when (kind) {
            TasksWidget::class.java.name -> TaskWidgetViews(context, id, settings)::build
            MonthAgendaWidget::class.java.name -> CalendarWidgetViews(context, id, settings)::monthAndAgenda
            else -> CalendarWidgetViews(context, id, settings)::large
        }
        manager.updateAppWidget(id, inAllSizes(manager.getAppWidgetOptions(id), build))
    }

    /** A widget has one size upright and another one sideways. */
    private fun inAllSizes(options: Bundle, build: (Float, Float) -> RemoteViews): RemoteViews {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            @Suppress("DEPRECATION")
            val sizes = options.getParcelableArrayList<SizeF>(AppWidgetManager.OPTION_APPWIDGET_SIZES)
            // More of them could be too much for one message to the launcher.
            val some = sizes.orEmpty().filter { it.width > 0 && it.height > 0 }.distinct().take(3)
            if (some.isNotEmpty()) return RemoteViews(some.associateWith { build(it.width, it.height) })
        }
        val size = { name: String, usual: Int -> options.getInt(name).takeIf { it > 0 } ?: usual }
        return build(
            size(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 320).toFloat(),
            size(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 180).toFloat(),
        )
    }

    /** Not to the second, so Android needs no permission for it. */
    fun wakeAtMidnight(context: Context) {
        val intent = Intent(REFRESH, null, context, MonthAgendaWidget::class.java)
        val pending = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
        val midnight = (Day.today() + 1).startSeconds()
        context.getSystemService(AlarmManager::class.java)
            .set(AlarmManager.RTC, midnight * 1000 + 1000, pending)
    }

    /** Tells the page of the app what to show. `window.almanaccOpen` reads it. */
    fun target(kind: String, id: Long? = null, day: Day? = null): String =
        JSONObject().put("kind", kind).put("id", id).put("day", day?.iso()).toString()

    fun openIntent(context: Context, target: String): Intent =
        (context.packageManager.getLaunchIntentForPackage(context.packageName) ?: Intent())
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            .putExtra(OPEN, target)

    fun open(context: Context, target: String): PendingIntent = PendingIntent.getActivity(
        context, target.hashCode(), openIntent(context, target),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** The rows of a list fill in what was tapped. */
    fun tapTemplate(context: Context): PendingIntent {
        val intent = Intent(context, WidgetTapActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
        val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        return PendingIntent.getActivity(
            context, 0, intent, mutable or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }

    /** Turns a widget to another place. */
    fun turn(context: Context, id: Int, place: Long): PendingIntent {
        val intent = Intent(TURN, null, context, MonthAgendaWidget::class.java)
            .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
            .putExtra(PLACE, place)
        return PendingIntent.getBroadcast(
            context, "$id $place".hashCode(), intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }
}

abstract class Widget : AppWidgetProvider() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Widgets.TURN -> {
                val id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, 0)
                WidgetPlace.set(context, id, intent.getLongExtra(Widgets.PLACE, 0))
                inBackground { Widgets.update(context, AppWidgetManager.getInstance(context), id) }
            }
            Widgets.REFRESH, Intent.ACTION_TIME_CHANGED, Intent.ACTION_TIMEZONE_CHANGED,
            Intent.ACTION_LOCALE_CHANGED -> inBackground { Widgets.refresh(context) }
            else -> super.onReceive(context, intent)
        }
    }

    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) =
        inBackground {
            for (id in ids) Widgets.update(context, manager, id)
            Widgets.wakeAtMidnight(context)
        }

    override fun onAppWidgetOptionsChanged(
        context: Context, manager: AppWidgetManager, id: Int, options: Bundle,
    ) = inBackground { Widgets.update(context, manager, id) }

    override fun onDeleted(context: Context, ids: IntArray) {
        val edit = WidgetSettings.store(context).edit()
        for (id in ids) edit.remove("$id").remove("$id-place")
        edit.apply()
    }

    /** Android keeps the process alive until `finish`. */
    private fun inBackground(work: () -> Unit) {
        val pending: PendingResult? = goAsync()
        Widgets.run({ pending?.finish() }, work)
    }
}

/** The days of a month, and beside them what comes next. */
class MonthAgendaWidget : Widget()

/** A schedule, three days, a week or a month. */
class CalendarWidget : Widget()

class TasksWidget : Widget()
