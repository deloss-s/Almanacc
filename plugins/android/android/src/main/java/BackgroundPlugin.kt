package io.github.deloss_s.almanacc.background

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import androidx.activity.result.ActivityResult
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
internal class SaveFileArgs {
    lateinit var name: String
    lateinit var content: String
}

/** Android asks for it from version 17 on. Before that, every app may use the local network. */
private const val LOCAL_NETWORK = "localNetwork"
private const val ANDROID_17 = 37

@TauriPlugin(
    permissions = [
        Permission(strings = ["android.permission.ACCESS_LOCAL_NETWORK"], alias = LOCAL_NETWORK)
    ]
)
class BackgroundPlugin(private val activity: Activity) : Plugin(activity) {
    init {
        NativeSync.provideSecrets(SecretStore(activity.applicationContext))
    }

    /** The home screen comes back, perhaps with a widget that shows what was changed here. */
    override fun onStop() = Widgets.refreshSoon(activity)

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
