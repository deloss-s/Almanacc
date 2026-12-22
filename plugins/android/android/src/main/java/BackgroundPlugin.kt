package io.github.deloss_s.almanacc.background

import android.app.Activity
import android.os.Build
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.PermissionState
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
internal class ScheduleSyncArgs {
    lateinit var dataDirectory: String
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

    @PermissionCallback
    fun onLocalNetworkAnswer(invoke: Invoke) = answer(invoke, isLocalNetworkAllowed(), true)

    private fun isLocalNetworkAllowed() =
        getPermissionState(LOCAL_NETWORK) == PermissionState.GRANTED

    private fun answer(invoke: Invoke, allowed: Boolean, asked: Boolean) =
        invoke.resolve(JSObject().put("allowed", allowed).put("asked", asked))
}
