package io.github.artcraftandroid.procraft.canvas

import android.app.ActivityManager
import android.app.Application
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.Executors

internal object StartupPreloader {
    private val stateLock = Any()
    private var scheduled = false
    private var generation = 0L
    private var activeJob: kotlinx.coroutines.Job? = null
    private val dispatcher = Executors.newSingleThreadExecutor { task ->
        Thread({
            android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_LOWEST)
            task.run()
        }, "hanacreate-preload").apply {
            priority = Thread.MIN_PRIORITY
            isDaemon = true
        }
    }.let { it.asCoroutineDispatcher() }

    fun schedule(
        scope: CoroutineScope,
        application: Application,
        canContinue: () -> Boolean,
        prepareGpu: () -> Unit,
        prepareBrushes: (ULong) -> Boolean,
    ) {
        val runGeneration = synchronized(stateLock) {
            if (scheduled) return
            scheduled = true
            generation
        }
        val job = scope.launch(start = CoroutineStart.LAZY) {
            var completed = false
            try {
                if (!canContinue()) return@launch
                withContext(Dispatchers.IO) io@ {
                    val memory = ActivityManager.MemoryInfo()
                    application.getSystemService(ActivityManager::class.java).getMemoryInfo(memory)
                    if (!io.github.artcraftandroid.procraft.core.startupPreloadMemoryAdmitted(memory.availMem.toULong(), memory.threshold.toULong())) return@io
                    withContext(dispatcher) preload@ {
                        currentCoroutineContext().ensureActive()
                        if (!canContinue()) return@preload
                        prepareGpu()
                        currentCoroutineContext().ensureActive()
                        if (!canContinue()) return@preload
                        val current = ActivityManager.MemoryInfo()
                        application.getSystemService(ActivityManager::class.java).getMemoryInfo(current)
                        val brushBudget = io.github.artcraftandroid.procraft.core.startupPreloadBudgetBytes(
                            current.availMem.toULong(),
                            current.threshold.toULong(),
                            32uL * 1024uL * 1024uL,
                        )
                        if (brushBudget == 0uL || !canContinue()) return@preload
                        completed = prepareBrushes(brushBudget)
                    }
                }
            } finally {
                synchronized(stateLock) {
                    if (generation == runGeneration) {
                        if (!completed) scheduled = false
                        activeJob = null
                    }
                }
            }
        }
        synchronized(stateLock) {
            if (generation == runGeneration && scheduled) activeJob = job else job.cancel()
        }
        job.start()
    }

    /** A pressure callback invalidates speculative work; the next foreground opportunity may retry. */
    fun cancelForMemoryPressure() {
        synchronized(stateLock) {
            generation++
            activeJob?.cancel()
            activeJob = null
            scheduled = false
        }
    }
}
