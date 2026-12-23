package io.github.deloss_s.almanacc.background

import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.json.JSONArray
import org.json.JSONObject

/** Shows new mail. Rust calls it from any thread, with or without a window. */
internal class MailNotifier(private val context: Context) {
    /** `json` is a list of `News`. Always returns null, like all methods that Rust calls. */
    fun announce(json: String): String? {
        val manager = NotificationManagerCompat.from(context)
        // While the user looks at the list, a notification would only repeat it.
        if (isWatched || !manager.areNotificationsEnabled()) return null
        val news = JSONArray(json).let { list -> (0 until list.length()).map { list.getJSONObject(it) } }
        addChannel()
        if (news.size > MOST) show(manager, "many", many(news))
        else news.forEach { show(manager, it.getLong("id").toString(), one(it)) }
        return null
    }

    /** Events, tasks or their settings are different now. */
    fun plansChanged(@Suppress("UNUSED_PARAMETER") unused: String): String? {
        Reminders.checkSoon(context)
        return null
    }

    private fun one(mail: JSONObject): NotificationCompat.Builder {
        val subject = mail.getString("subject").ifBlank { context.getString(R.string.mail_no_subject) }
        // Much mail begins with its subject once more.
        val snippet = mail.getString("snippet").removePrefix(subject).trim()
        val target = JSONObject()
            .put("kind", "message")
            .put("id", mail.getLong("id"))
            .put("accountId", mail.getLong("accountId"))
            .put("threadId", mail.getString("threadId"))
        val reply = JSONObject(target.toString()).put("kind", "reply").toString()
        // On a locked phone, only the owner may delete.
        val delete = NotificationCompat.Action
            .Builder(0, context.getString(R.string.mail_delete), act(MailActionReceiver.DELETE, mail))
            .setAuthenticationRequired(true)
            .build()
        return usual(target)
            .addAction(delete)
            .addAction(0, context.getString(R.string.mail_read), act(MailActionReceiver.READ, mail))
            .addAction(0, context.getString(R.string.mail_reply), Widgets.open(context, reply))
            .setContentTitle(mail.getString("sender"))
            .setContentText(subject)
            .setStyle(NotificationCompat.BigTextStyle().bigText("$subject\n$snippet".trim()))
            .setSubText(mail.getString("address"))
            .setWhen(mail.getLong("receivedAt") * 1000)
            .setShowWhen(true)
    }

    private fun act(action: String, mail: JSONObject): PendingIntent {
        val id = mail.getLong("id")
        val intent = Intent(action, null, context, MailActionReceiver::class.java)
            .putExtra(MailActionReceiver.ID, id)
            .putExtra(MailActionReceiver.ACCOUNT, mail.getLong("accountId"))
            .putExtra(MailActionReceiver.THREAD, mail.getString("threadId"))
        return PendingIntent.getBroadcast(
            context, id.toInt(), intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }

    private fun many(news: List<JSONObject>): NotificationCompat.Builder {
        val title = context.getString(R.string.mail_many, news.size)
        val lines = NotificationCompat.InboxStyle()
        news.take(6).forEach { lines.addLine("${it.getString("sender")}: ${it.getString("subject")}") }
        return usual(JSONObject().put("kind", "mail"))
            .setContentTitle(title)
            .setContentText(news.map { it.getString("sender") }.distinct().take(3).joinToString(", "))
            .setStyle(lines)
    }

    private fun usual(target: JSONObject) = NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.notification_mail)
        .setColor(0xff0b57d0.toInt())
        .setCategory(NotificationCompat.CATEGORY_EMAIL)
        .setAutoCancel(true)
        .setContentIntent(Widgets.open(context, target.toString()))

    /** Without the permission `areNotificationsEnabled` is false. */
    @SuppressLint("MissingPermission")
    private fun show(manager: NotificationManagerCompat, tag: String, mail: NotificationCompat.Builder) =
        manager.notify(tag, MAIL, mail.build())

    private fun addChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val name = context.getString(R.string.mail_channel)
        context.getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_HIGH)
        )
    }

    companion object {
        /** Whether the window is on the screen. */
        @Volatile
        var isWatched = false

        private const val CHANNEL = "mail"
        private const val MAIL = 1

        /** More new messages than this are announced together. */
        private const val MOST = 5

        /** Only mail: a reminder still matters when the app is open. */
        fun clear(context: Context) {
            val manager = context.getSystemService(NotificationManager::class.java)
            for (shown in manager.activeNotifications) if (shown.id == MAIL) manager.cancel(shown.tag, MAIL)
        }

        fun clear(context: Context, message: Long) =
            NotificationManagerCompat.from(context).cancel(message.toString(), MAIL)
    }
}

/** Does what a button of a notification says, without opening the app. */
class MailActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getLongExtra(ID, 0)
        val thread = intent.getStringExtra(THREAD) ?: return
        val application = context.applicationContext
        MailNotifier.clear(application, id)
        val pending: PendingResult? = goAsync()
        Widgets.run({ pending?.finish() }) {
            NativeSync.prepare(application)
            val account = intent.getLongExtra(ACCOUNT, 0)
            NativeSync.changeMail(dataDirectory(application), id, account, thread, intent.action == DELETE)
            SyncWorker.soon(application)
        }
    }

    companion object {
        const val DELETE = "io.github.deloss_s.almanacc.DELETE_MAIL"
        const val READ = "io.github.deloss_s.almanacc.READ_MAIL"
        const val ID = "id"
        const val ACCOUNT = "account"
        const val THREAD = "thread"
    }
}
