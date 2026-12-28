// Settings -> Advanced -> About section: signed remote updater controls.
package com.qlzhj03.folia

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qlzhj03.folia.bridge.UpdateChannel
import com.qlzhj03.folia.bridge.UpdatePhase
import com.qlzhj03.folia.bridge.UpdateSnapshot
import com.qlzhj03.folia.spatial.sceneInk
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import java.util.Locale
import kotlin.time.Duration.Companion.milliseconds

@Composable
internal fun AboutSettingsSection(
    updater: UpdateManager,
    dark: Boolean,
    interactive: Boolean,
    channelMenuOpen: Boolean,
    onOpenChannelMenu: () -> Unit,
    onDismissChannelMenu: () -> Unit,
    sourceMenuOpen: Boolean,
    onOpenSourceMenu: () -> Unit,
    onDismissSourceMenu: () -> Unit,
) {
    val context = LocalContext.current
    val ink = sceneInk(dark)
    val accent = MaterialTheme.colorScheme.primary
    var snapshot by remember { mutableStateOf(updater.snapshot()) }

    LaunchedEffect(interactive, updater.channel) {
        while (isActive) {
            snapshot = updater.snapshot()
            val pollInterval = when (snapshot.phase) {
                UpdatePhase.DOWNLOADING -> 120.milliseconds
                UpdatePhase.CHECKING -> 180.milliseconds
                else -> 600.milliseconds
            }
            delay(pollInterval)
        }
    }

    val skipped = updater.isSkippedForCurrentView(snapshot)
    val effectivePhase = if (skipped) UpdatePhase.UP_TO_DATE else snapshot.phase
    val channelId = if (updater.channel == UpdateChannel.BETA) "beta" else "stable"
    val channelOptions = listOf("stable" to tr("android.channelStable"), "beta" to tr("android.channelBeta"))

    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        WindowGroup(null, dark) {
            Column(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                WindowText("Folia-rust-android v${updater.currentVersion}", ink, 16, FontWeight.SemiBold, lineHeight = 22)
                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    InfoBadge(updater.platformTargetLabel, accent, accent.copy(alpha = 0.13f))
                    if (updater.channel == UpdateChannel.BETA) {
                        InfoBadge(tr("android.channelBeta"), accent, accent.copy(alpha = 0.13f))
                    }
                }

                UpdateStatusBlock(
                    snapshot = snapshot,
                    phase = effectivePhase,
                    installNotice = if (updater.installNoticeKey != null) tr(updater.installNoticeKey!!) else null,
                    ink = ink,
                    accent = accent,
                )

                FlowRow(
                    modifier = Modifier.fillMaxWidth().padding(top = 2.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    when (effectivePhase) {
                        UpdatePhase.CHECKING -> {
                            ActionPill(tr("android.updateChecking"), ink.copy(alpha = 0.45f), ink.copy(alpha = 0.06f), enabled = false) {}
                        }
                        UpdatePhase.DOWNLOADING -> {
                            ActionPill(tr("android.updateDownloading"), ink.copy(alpha = 0.45f), ink.copy(alpha = 0.06f), enabled = false) {}
                        }
                        UpdatePhase.AVAILABLE -> {
                            ActionPill(tr("android.updateDownload"), Color.White, accent, enabled = interactive) {
                                updater.downloadNow()
                            }
                            ActionPill(tr("android.skipVersion"), ink.copy(alpha = 0.78f), ink.copy(alpha = 0.08f), enabled = interactive) {
                                updater.skipVersion(snapshot.version)
                            }
                        }
                        UpdatePhase.READY -> {
                            ActionPill(tr("android.installNow"), Color.White, accent, enabled = interactive) {
                                updater.installApk(context, snapshot.apkPath)
                            }
                            ActionPill(tr("android.recheck"), ink.copy(alpha = 0.78f), ink.copy(alpha = 0.08f), enabled = interactive) {
                                updater.checkNow(manual = true)
                            }
                        }
                        UpdatePhase.IDLE, UpdatePhase.UP_TO_DATE, UpdatePhase.ERROR -> {
                            ActionPill(tr("android.checkUpdates"), Color.White, accent, enabled = interactive) {
                                updater.checkNow(manual = true)
                            }
                            if (effectivePhase == UpdatePhase.ERROR && snapshot.url.isNotEmpty()) {
                                ActionPill(tr("android.retryDownload"), ink.copy(alpha = 0.78f), ink.copy(alpha = 0.08f), enabled = interactive) {
                                    updater.downloadNow()
                                }
                            }
                        }
                    }
                }
            }
        }

        WindowGroup(tr("android.updateOptions"), dark) {
            SettingsDropdownRow(
                title = tr("android.updateChannel"),
                value = channelId,
                options = channelOptions,
                dark = dark,
                expanded = channelMenuOpen && interactive,
                onOpen = onOpenChannelMenu,
                onDismiss = onDismissChannelMenu,
            ) { id ->
                val next = if (id == "beta") UpdateChannel.BETA else UpdateChannel.STABLE
                updater.setUpdateChannel(next)
                snapshot = updater.snapshot()
                onDismissChannelMenu()
            }
            AboutToggleRow(
                title = tr("android.autoCheckUpdates"),
                detail = tr("android.autoCheckUpdatesDesc"),
                checked = updater.autoCheckEnabled,
                dark = dark,
                onCheckedChange = updater::setAutoCheck,
            )
        }
    }
}

@Composable
internal fun AdvancedSettingsSection(
    updater: UpdateManager,
    dark: Boolean,
    interactive: Boolean,
) {
    val context = LocalContext.current
    val ink = sceneInk(dark)
    val accent = MaterialTheme.colorScheme.primary
    var logStats by remember { mutableStateOf(updater.diagnosticLogStats()) }
    var logNotice by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(interactive) {
        while (isActive) {
            logStats = updater.diagnosticLogStats()
            delay(if (logStats.enabled) 500.milliseconds else 1200.milliseconds)
        }
    }

    val logBytes = logStats.sizeBytes.toLong()
    val previewBg = if (dark) Color.Black.copy(alpha = 0.24f) else ink.copy(alpha = 0.05f)

    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        WindowGroup(tr("android.diagnosticLogs"), dark) {
            AboutToggleRow(
                title = tr("android.recordLogs"),
                detail = tr("android.recordLogsDesc"),
                checked = logStats.enabled,
                dark = dark,
            ) { enabled ->
                updater.setDiagnosticLogging(enabled)
                logStats = updater.diagnosticLogStats()
                logNotice = null
            }
            val summary = if (logBytes > 0L) {
                tr("android.logsSummary", "lines" to logStats.lineCount.toString(), "size" to formatBytes(logBytes))
            } else if (logStats.enabled) {
                tr("android.logsEnabledWaiting")
            } else {
                tr("android.logsDisabled")
            }
            WindowText(
                text = summary,
                color = ink.copy(alpha = 0.56f),
                size = 12,
                lineHeight = 18,
                modifier = Modifier.padding(bottom = 8.dp),
            )
            if (logStats.recentLines.isNotEmpty()) {
                Column(
                    modifier = Modifier.fillMaxWidth()
                        .padding(bottom = 8.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(previewBg)
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    logStats.recentLines.forEach { line ->
                        BasicText(
                            text = line,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            style = TextStyle(
                                color = ink.copy(alpha = 0.76f),
                                fontSize = 10.5.sp,
                                lineHeight = 14.5.sp,
                                fontFamily = FontFamily.Monospace,
                            ),
                        )
                    }
                }
            }
            if (!logNotice.isNullOrBlank()) {
                WindowText(
                    text = logNotice!!,
                    color = MaterialTheme.colorScheme.error,
                    size = 12,
                    lineHeight = 18,
                    modifier = Modifier.padding(bottom = 6.dp),
                )
            }
            FlowRow(
                modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                ActionPill(tr("android.exportLogs"), Color.White, accent, enabled = interactive) {
                    logNotice = updater.exportDiagnosticLog(context)
                    logStats = updater.diagnosticLogStats()
                }
                ActionPill(
                    tr("android.clearLogs"),
                    ink.copy(alpha = 0.78f),
                    ink.copy(alpha = 0.08f),
                    enabled = interactive && logBytes > 0L,
                ) {
                    updater.clearDiagnosticLog()
                    logStats = updater.diagnosticLogStats()
                    logNotice = null
                }
            }
        }
    }
}

@Composable
private fun UpdateStatusBlock(
    snapshot: UpdateSnapshot,
    phase: UpdatePhase,
    installNotice: String?,
    ink: Color,
    accent: Color,
) {
    val errorColor = MaterialTheme.colorScheme.error
    when (phase) {
        UpdatePhase.IDLE -> Unit
        UpdatePhase.CHECKING -> {
            WindowText(tr("android.updateStatusChecking"), ink.copy(alpha = 0.68f), 13, lineHeight = 19)
            LinearProgressIndicator(
                modifier = Modifier.fillMaxWidth().height(4.dp).clip(CircleShape),
                color = accent,
                trackColor = ink.copy(alpha = 0.10f),
            )
        }
        UpdatePhase.UP_TO_DATE -> {
            WindowText(tr("android.updateUpToDate"), ink.copy(alpha = 0.68f), 13, lineHeight = 19)
        }
        UpdatePhase.AVAILABLE -> {
            WindowText(tr("android.updateAvailable", "version" to snapshot.version), accent, 13, FontWeight.SemiBold, lineHeight = 19)
            if (snapshot.notes.isNotBlank()) {
                WindowText(snapshot.notes, ink.copy(alpha = 0.72f), 12, lineHeight = 18)
            }
        }
        UpdatePhase.DOWNLOADING -> {
            val total = snapshot.totalBytes.toLong()
            val done = snapshot.downloadedBytes.toLong()
            val ratio = if (total > 0L) (done.toFloat() / total.toFloat()).coerceIn(0f, 1f) else 0f
            val pct = (ratio * 100f).toInt().coerceIn(0, 100)
            val speedMb = snapshot.speedBps.toDouble() / (1024.0 * 1024.0)
            val progressText = if (total > 0L) {
                String.format(Locale.ROOT, "%s / %s · %.2f MB/s · %d%%", formatBytes(done), formatBytes(total), speedMb, pct)
            } else {
                String.format(Locale.ROOT, "%s · %.2f MB/s", formatBytes(done), speedMb)
            }
            WindowText(tr("android.updateDownloadingVersion", "version" to snapshot.version), accent, 13, FontWeight.SemiBold, lineHeight = 19)
            if (total > 0L) {
                LinearProgressIndicator(
                    progress = { ratio },
                    modifier = Modifier.fillMaxWidth().height(5.dp).clip(CircleShape),
                    color = accent,
                    trackColor = ink.copy(alpha = 0.10f),
                )
            } else {
                LinearProgressIndicator(
                    modifier = Modifier.fillMaxWidth().height(5.dp).clip(CircleShape),
                    color = accent,
                    trackColor = ink.copy(alpha = 0.10f),
                )
            }
            WindowText(progressText, ink.copy(alpha = 0.65f), 12, lineHeight = 18)
        }
        UpdatePhase.READY -> {
            WindowText(tr("android.updateReady", "version" to snapshot.version), accent, 13, FontWeight.SemiBold, lineHeight = 19)
            if (snapshot.notes.isNotBlank()) {
                WindowText(snapshot.notes, ink.copy(alpha = 0.72f), 12, lineHeight = 18)
            }
        }
        UpdatePhase.ERROR -> {
            WindowText(snapshot.error.ifBlank { tr("android.updateCheckFailed") }, errorColor, 12, lineHeight = 18)
        }
    }
    if (!installNotice.isNullOrBlank()) {
        WindowText(installNotice, errorColor, 12, lineHeight = 18)
    }
}

@Composable
private fun InfoBadge(text: String, textColor: Color, bgColor: Color) {
    Box(
        Modifier.clip(CircleShape)
            .background(bgColor)
            .padding(horizontal = 9.dp, vertical = 3.dp),
    ) {
        WindowText(
            text,
            textColor,
            11,
            FontWeight.Medium,
            lineHeight = 16,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun ActionPill(label: String, textColor: Color, bgColor: Color, enabled: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.clip(CircleShape)
            .background(bgColor)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        WindowText(
            label,
            textColor,
            13,
            FontWeight.SemiBold,
            lineHeight = 18,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun AboutToggleRow(
    title: String,
    detail: String,
    checked: Boolean,
    dark: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val ink = sceneInk(dark)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f).padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            WindowText(title, ink, 15, FontWeight.Medium, lineHeight = 22)
            WindowText(detail, ink.copy(alpha = 0.55f), 12, lineHeight = 18)
        }
        Switch(checked = checked, onCheckedChange = onCheckedChange, modifier = Modifier.semantics { contentDescription = title })
    }
}

private fun formatBytes(bytes: Long): String {
    val mb = bytes.toDouble() / (1024.0 * 1024.0)
    return if (mb >= 0.1) String.format(Locale.ROOT, "%.1f MB", mb)
    else String.format(Locale.ROOT, "%.0f KB", bytes.toDouble() / 1024.0)
}
