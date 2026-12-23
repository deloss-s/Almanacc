package io.github.deloss_s.almanacc.background

import android.content.Context

/** Entry point into the Rust core. It needs no Activity and no WebView. */
internal object NativeSync {
    init {
        System.loadLibrary("almanacc_lib")
    }

    /** Must come before everything else that needs passwords or can bring new mail. */
    fun prepare(context: Context) {
        val application = context.applicationContext
        provide(SecretStore(application), MailNotifier(application))
    }

    @JvmStatic
    private external fun provide(store: SecretStore, notifier: MailNotifier)

    /** Syncs all accounts and returns the number of new messages. Throws when sync fails. */
    @JvmStatic
    external fun run(dataDirectory: String): Long

    /** Calendars, lists, events and tasks as JSON. The end of the period is exclusive. */
    @JvmStatic
    external fun readForWidgets(
        dataDirectory: String, from: Long, to: Long, fromDate: String, toDate: String,
    ): String

    /** What to remind of now, and when the next one comes, as JSON. */
    @JvmStatic
    external fun readReminders(dataDirectory: String): String

    @JvmStatic
    external fun completeTask(dataDirectory: String, id: Long, completed: Boolean)

    /** Moves a message to the trash, or marks it as read. */
    @JvmStatic
    external fun changeMail(
        dataDirectory: String, id: Long, accountId: Long, threadId: String, delete: Boolean,
    )
}
