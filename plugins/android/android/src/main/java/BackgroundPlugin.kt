package io.github.deloss_s.almanacc.background

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

@InvokeArg
internal class ScheduleSyncArgs {
    lateinit var dataDirectory: String
}

@TauriPlugin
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
}
