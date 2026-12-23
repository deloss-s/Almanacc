package io.github.deloss_s.almanacc.background

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.OpenableColumns
import android.provider.Settings
import androidx.activity.result.ActivityResult
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.PermissionState
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.IOException
import kotlin.concurrent.thread

@InvokeArg
internal class ScheduleSyncArgs {
    lateinit var dataDirectory: String
}

@InvokeArg
internal class AccessArgs {
    /** `once` for the first time, `notifications` or `battery` when the user wants it, or nothing. */
    var ask: String? = null
}

@InvokeArg
internal class SaveFileArgs {
    lateinit var name: String
    lateinit var content: String
}

/** Android asks for it from version 17 on. Before that, every app may use the local network. */
private const val LOCAL_NETWORK = "localNetwork"
private const val ANDROID_17 = 37

private const val NOTIFICATIONS = "notifications"

@TauriPlugin(
    permissions = [
        Permission(strings = ["android.permission.ACCESS_LOCAL_NETWORK"], alias = LOCAL_NETWORK),
        Permission(strings = ["android.permission.POST_NOTIFICATIONS"], alias = NOTIFICATIONS),
    ]
)
class BackgroundPlugin(private val activity: Activity) : Plugin(activity) {
    init {
        NativeSync.prepare(activity.applicationContext)
        // The window can be on the screen before this plugin exists, and then `onResume` was missed.
        val window = (activity as? LifecycleOwner)?.lifecycle
        MailNotifier.isWatched = window?.currentState?.isAtLeast(Lifecycle.State.STARTED) == true
        if (MailNotifier.isWatched) MailNotifier.clear(activity)
        Reminders.checkSoon(activity)
    }

    /** The home screen comes back, perhaps with a widget that shows what was changed here. */
    override fun onStop() {
        MailNotifier.isWatched = false
        Widgets.refreshSoon(activity)
        Reminders.checkSoon(activity)
    }

    /** What the notifications said is on the screen now. */
    override fun onResume() {
        MailNotifier.isWatched = true
        MailNotifier.clear(activity)
    }

    /** Whether Android lets the app show new mail and check for it in time. */
    @Command
    fun access(invoke: Invoke) {
        val ask = invoke.parseArgs(AccessArgs::class.java).ask
        val store = activity.getSharedPreferences("access", Activity.MODE_PRIVATE)
        val isFirst = !store.getBoolean("asked", false)
        val isAllowed = NotificationManagerCompat.from(activity).areNotificationsEnabled()
        when {
            ask == "battery" && !isBatteryFree() -> open(
                invoke,
                Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${activity.packageName}")),
            )
            ask == null || ask == "battery" || isAllowed || (ask == "once" && !isFirst) -> onAccess(invoke)
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                (isFirst || activity.shouldShowRequestPermissionRationale("android.permission.POST_NOTIFICATIONS")) -> {
                store.edit().putBoolean("asked", true).apply()
                requestPermissionForAlias(NOTIFICATIONS, invoke, "onAccess")
            }
            // Android does not ask again, so only its settings can change it.
            ask == "notifications" && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O -> open(
                invoke,
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName),
            )
            else -> onAccess(invoke)
        }
    }

    private fun open(invoke: Invoke, intent: Intent) = try {
        startActivityForResult(invoke, intent, "onAccessChanged")
    } catch (_: ActivityNotFoundException) {
        onAccess(invoke)
    }

    @ActivityCallback
    fun onAccessChanged(invoke: Invoke, @Suppress("UNUSED_PARAMETER") result: ActivityResult) = onAccess(invoke)

    @PermissionCallback
    fun onAccess(invoke: Invoke) = invoke.resolve(
        JSObject()
            .put("notifications", NotificationManagerCompat.from(activity).areNotificationsEnabled())
            .put("battery", isBatteryFree())
    )

    private fun isBatteryFree() =
        activity.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(activity.packageName)

    @Command
    fun scheduleSync(invoke: Invoke) {
        val args = invoke.parseArgs(ScheduleSyncArgs::class.java)
        SyncWorker.schedule(activity.applicationContext, args.dataDirectory)
        invoke.resolve()
    }

    @Command
    fun allowLocalNetwork(invoke: Invoke) {
        if (Build.VERSION.SDK_INT < ANDROID_17 || isLocalNetworkAllowed()) answer(invoke, true, false)
        else requestPermissionForAlias(LOCAL_NETWORK, invoke, "onLocalNetworkAnswer")
    }

    @Command
    fun saveFile(invoke: Invoke) {
        val args = invoke.parseArgs(SaveFileArgs::class.java)
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            // With an exact type Android could add another ending to the name.
            .setType("application/octet-stream")
            .putExtra(Intent.EXTRA_TITLE, args.name)
        startActivityForResult(invoke, intent, "onPlaceChosen")
    }

    @ActivityCallback
    fun onPlaceChosen(invoke: Invoke, result: ActivityResult) {
        val place = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || place == null) {
            invoke.resolve(JSObject())
            return
        }
        // The place can be in the cloud, so this must not block the screen.
        thread {
            try {
                val args = invoke.parseArgs(SaveFileArgs::class.java)
                val stream = activity.contentResolver.openOutputStream(place, "wt")
                    ?: throw IOException("the place cannot be opened")
                stream.use { it.write(args.content.toByteArray()) }
                invoke.resolve(JSObject().put("name", nameOf(place) ?: args.name))
            } catch (error: Exception) {
                invoke.reject("the file could not be saved: ${error.message}")
            }
        }
    }

    private fun nameOf(place: Uri) =
        activity.contentResolver
            .query(place, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null }

    @PermissionCallback
    fun onLocalNetworkAnswer(invoke: Invoke) = answer(invoke, isLocalNetworkAllowed(), true)

    private fun isLocalNetworkAllowed() =
        getPermissionState(LOCAL_NETWORK) == PermissionState.GRANTED

    private fun answer(invoke: Invoke, allowed: Boolean, asked: Boolean) =
        invoke.resolve(JSObject().put("allowed", allowed).put("asked", asked))
}
