package io.github.deloss_s.almanacc.background

import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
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

    private fun one(mail: JSONObject): NotificationCompat.Builder {
        val subject = mail.getString("subject").ifBlank { context.getString(R.string.mail_no_subject) }
        val snippet = mail.getString("snippet")
        val target = JSONObject()
            .put("kind", "message")
            .put("accountId", mail.getLong("accountId"))
            .put("threadId", mail.getString("threadId"))
        return usual(target)
            .setContentTitle(mail.getString("sender"))
            .setContentText(subject)
            .setStyle(NotificationCompat.BigTextStyle().bigText("$subject\n$snippet".trim()))
            .setSubText(mail.getString("address"))
            .setWhen(mail.getLong("receivedAt") * 1000)
            .setShowWhen(true)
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

        fun clear(context: Context) = NotificationManagerCompat.from(context).cancelAll()
    }
}
