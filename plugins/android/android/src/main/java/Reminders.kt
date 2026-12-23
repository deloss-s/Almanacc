package io.github.deloss_s.almanacc.background

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Build
import android.text.format.DateFormat
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import java.util.Date
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject

/**
 * Reminds of events and tasks to the minute, also while the app is closed. Rust knows what is due
 * and when the next one comes, and there is one alarm for that. See reminders.rs.
 */
internal object Reminders {
    const val RING = "io.github.deloss_s.almanacc.RING"
    const val DONE = "io.github.deloss_s.almanacc.COMPLETE_TASK"
    const val ID = "id"
    const val TAG = "tag"
    const val REMINDER = 2
    private const val CHANNEL = "reminders"
    private const val SHOWN = "shown"

    private val isWaiting = AtomicBoolean()

    /** After every change of events, tasks or settings. Many changes at once need one look. */
    fun checkSoon(context: Context) {
        val application = context.applicationContext
        if (isWaiting.compareAndSet(false, true)) Widgets.run {
            isWaiting.set(false)
            check(application)
        }
    }

    /** Shows what is due and has not been shown yet, and sets the alarm for the next one. */
    fun check(context: Context) {
        NativeSync.prepare(context)
        val found = JSONObject(NativeSync.readReminders(dataDirectory(context)))
        wakeAt(context, if (found.isNull("next")) null else found.getLong("next"))
        val manager = NotificationManagerCompat.from(context)
        if (!manager.areNotificationsEnabled()) return
        val store = context.getSharedPreferences("reminders", Context.MODE_PRIVATE)
        val shown = store.getStringSet(SHOWN, null).orEmpty()
        val list = found.getJSONArray("due")
        val due = (0 until list.length()).map { list.getJSONObject(it) }
        // What is over leaves the list of Rust, and then nobody has to remember it.
        store.edit().putStringSet(SHOWN, due.map { it.getString("key") }.toSet()).apply()
        val news = due.filter { it.getString("key") !in shown }
        if (news.isEmpty()) return
        addChannel(context)
        for (one in news) show(context, manager, one, found.getBoolean("quiet"))
    }

    /** Without the permission `areNotificationsEnabled` is false. */
    @SuppressLint("MissingPermission")
    private fun show(context: Context, manager: NotificationManagerCompat, one: JSONObject, quiet: Boolean) {
        val id = one.getLong("id")
        val tag = one.getString("tag")
        val isTask = one.getBoolean("isTask")
        val startsAt = if (one.isNull("startsAt")) null else one.getLong("startsAt")
        val text = listOf(time(context, one, startsAt), one.getString("location"))
            .filter { it.isNotBlank() }.joinToString("\n")
        val target = Widgets.target(if (isTask) "task" else "event", id, Day.parse(one.getString("day")))
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(if (isTask) R.drawable.notification_task else R.drawable.notification_event)
            .setColor(color(one.getString("color")))
            .setCategory(if (isTask) NotificationCompat.CATEGORY_REMINDER else NotificationCompat.CATEGORY_EVENT)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentTitle(one.getString("title").ifBlank { context.getString(R.string.reminder_no_title) })
            .setContentText(text.replace("\n", " · "))
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .setSilent(quiet)
            .setContentIntent(Widgets.open(context, target))
        // Android writes "in 10 min" for a time that is still to come.
        if (startsAt != null) notification.setWhen(startsAt * 1000).setShowWhen(true)
        if (isTask) {
            val done = Intent(DONE, null, context, ReminderReceiver::class.java).putExtra(ID, id).putExtra(TAG, tag)
            val pending = PendingIntent.getBroadcast(
                context, id.toInt(), done, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            notification.addAction(0, context.getString(R.string.reminder_done), pending)
        }
        manager.notify(tag, REMINDER, notification.build())
    }

    /** `6:00 PM – 9:00 PM`, with the day in front if it is not today. */
    private fun time(context: Context, one: JSONObject, startsAt: Long?): String {
        val day = Day.parse(one.getString("day"))
        val format = DateFormat.getTimeFormat(context)
        val clock = { seconds: Long -> format.format(Date(seconds * 1000)) }
        val times = when {
            startsAt == null -> context.getString(R.string.widget_all_day)
            one.isNull("endsAt") || one.getLong("endsAt") <= startsAt -> clock(startsAt)
            else -> "${clock(startsAt)} – ${clock(one.getLong("endsAt"))}"
        }
        return when (day) {
            Day.today() -> times
            Day.today() + 1 -> "${context.getString(R.string.reminder_tomorrow)}, $times"
            else -> "${day.dated()}, $times"
        }
    }

    private fun color(text: String) = try {
        Color.parseColor(text)
    } catch (_: IllegalArgumentException) {
        0xff0b57d0.toInt()
    }

    private fun wakeAt(context: Context, seconds: Long?) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val intent = Intent(RING, null, context, ReminderReceiver::class.java)
        val pending = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
        if (seconds == null) return alarms.cancel(pending)
        val isExact = Build.VERSION.SDK_INT < Build.VERSION_CODES.S || alarms.canScheduleExactAlarms()
        if (isExact) alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, seconds * 1000, pending)
        else alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, seconds * 1000, pending)
    }

    private fun addChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val name = context.getString(R.string.reminder_channel)
        context.getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_HIGH)
        )
    }
}

/** The alarm, the button of a task, and moments at which Android forgets alarms or the clock jumps. */
class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val application = context.applicationContext
        val pending: PendingResult? = goAsync()
        Widgets.run({ pending?.finish() }) {
            if (intent.action == Reminders.DONE) {
                NotificationManagerCompat.from(application)
                    .cancel(intent.getStringExtra(Reminders.TAG), Reminders.REMINDER)
                NativeSync.prepare(application)
                NativeSync.completeTask(dataDirectory(application), intent.getLongExtra(Reminders.ID, 0), true)
                SyncWorker.soon(application)
                Widgets.refresh(application)
            }
            Reminders.check(application)
            Log.i("AlmanaccReminders", "Checked after ${intent.action}")
        }
    }
}
