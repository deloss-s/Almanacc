package io.github.deloss_s.almanacc.background

import android.content.Context
import android.util.Log
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.util.concurrent.TimeUnit

class SyncWorker(context: Context, parameters: WorkerParameters) : Worker(context, parameters) {
    override fun doWork(): Result {
        val directory = inputData.getString(DATA_DIRECTORY) ?: return Result.failure()
        return try {
            NativeSync.prepare(applicationContext)
            val added = NativeSync.run(directory)
            Log.i(TAG, "Background sync finished, new messages: $added")
            Result.success()
        } catch (error: RuntimeException) {
            Log.w(TAG, "Background sync failed", error)
            Result.retry()
        } finally {
            // Even a sync that failed may have brought something.
            Widgets.refreshSoon(applicationContext)
            Reminders.checkSoon(applicationContext)
        }
    }

    companion object {
        private const val TAG = "AlmanaccSync"
        private const val WORK_NAME = "mail-sync"
        private const val DATA_DIRECTORY = "dataDirectory"

        /** Android does not run periodic work more often than every 15 minutes. */
        private const val INTERVAL_MINUTES = 15L

        private val online =
            Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

        /** Sends what was changed in a widget or a notification. Some seconds later, in case there is more to come. */
        fun soon(context: Context) {
            val request = OneTimeWorkRequest.Builder(SyncWorker::class.java)
                .setInputData(workDataOf(DATA_DIRECTORY to dataDirectory(context)))
                .setConstraints(online)
                .setInitialDelay(5, TimeUnit.SECONDS)
                .build()
            WorkManager.getInstance(context)
                .enqueueUniqueWork("widget-change", ExistingWorkPolicy.REPLACE, request)
        }

        fun schedule(context: Context, dataDirectory: String) {
            val request = PeriodicWorkRequest
                .Builder(SyncWorker::class.java, INTERVAL_MINUTES, TimeUnit.MINUTES)
                .setInputData(workDataOf(DATA_DIRECTORY to dataDirectory))
                .setConstraints(online)
                .build()
            WorkManager.getInstance(context)
                .enqueueUniquePeriodicWork(WORK_NAME, ExistingPeriodicWorkPolicy.UPDATE, request)
        }
    }
}
