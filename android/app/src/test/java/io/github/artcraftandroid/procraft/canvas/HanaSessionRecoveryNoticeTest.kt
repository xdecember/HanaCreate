package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.core.NativeRecoveryConfidence
import io.github.artcraftandroid.procraft.core.NativeRecoveryReport
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HanaSessionRecoveryNoticeTest {
    @Test
    fun pendingSidecarRecoveryRemainsVisibleAfterNativeReplay() {
        val beforeOpen = NativeRecoveryReport(
            confidence = NativeRecoveryConfidence.PENDING_EDITS,
            checkpointRevision = 3uL,
            verifiedObjects = 4uL,
            verifiedObjectBytes = 4096uL,
            pendingTransactions = 2uL,
            oldestPendingRevision = 4uL,
            newestPendingRevision = 5uL,
            issue = null,
            issueDescription = null,
        )

        val notice = requireNotNull(nativeRecoveryNotice(beforeOpen))

        assertTrue(notice.contains("2 pending journal transactions"))
        assertTrue(notice.contains("separate legacy artwork"))
        assertTrue(notice.contains("not merged into that canvas"))
    }

    @Test
    fun missingCheckpointAndUnrecoverableSidecarsRequireAnExplicitOpenDecision() {
        val missingCheckpoint = NativeRecoveryReport(
            confidence = NativeRecoveryConfidence.NO_CHECKPOINT,
            checkpointRevision = 0uL,
            verifiedObjects = 0uL,
            verifiedObjectBytes = 0uL,
            pendingTransactions = 0uL,
            oldestPendingRevision = null,
            newestPendingRevision = null,
            issue = null,
            issueDescription = null,
        )
        val unrecoverable = NativeRecoveryReport(
            confidence = NativeRecoveryConfidence.UNRECOVERABLE,
            checkpointRevision = 3uL,
            verifiedObjects = 4uL,
            verifiedObjectBytes = 4096uL,
            pendingTransactions = 0uL,
            oldestPendingRevision = null,
            newestPendingRevision = null,
            issue = null,
            issueDescription = "a referenced object is missing",
        )

        assertTrue(requireNotNull(nativeRecoveryNotice(missingCheckpoint)).contains("no committed checkpoint"))
        assertTrue(requireNotNull(nativeRecoveryNotice(unrecoverable)).contains("marked unrecoverable"))
    }

    @Test
    fun completeSidecarWithoutIssuesDoesNotShowRecoveryWarning() {
        val complete = NativeRecoveryReport(
            confidence = NativeRecoveryConfidence.COMPLETE,
            checkpointRevision = 3uL,
            verifiedObjects = 4uL,
            verifiedObjectBytes = 4096uL,
            pendingTransactions = 0uL,
            oldestPendingRevision = null,
            newestPendingRevision = null,
            issue = null,
            issueDescription = null,
        )

        assertNull(nativeRecoveryNotice(complete))
    }
}
