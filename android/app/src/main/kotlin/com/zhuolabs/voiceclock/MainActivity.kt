package com.zhuolabs.voiceclock

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.zhuolabs.voiceclock.ui.theme.VoiceClockTheme
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private val store by lazy { PackStore(applicationContext) }
    private val scheduler by lazy { AlarmScheduler(applicationContext) }
    private var snapshot by mutableStateOf<Snapshot?>(null)
    private var pendingImport by mutableStateOf<StagedPack?>(null)
    private var paused by mutableStateOf(false)
    private var exactAllowed by mutableStateOf(false)
    private var notificationAllowed by mutableStateOf(false)
    private var next by mutableStateOf<AlarmBatch?>(null)
    private var busy by mutableStateOf(false)
    private var status by mutableStateOf<String?>(null)
    private val filePicker = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) import(uri)
    }
    private val notificationPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        refresh()
        if (!it && Build.VERSION.SDK_INT >= 33 &&
            !shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)) {
            openNotificationSettings()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    next = snapshot?.let { nextBatch(it.pack, Instant.now(), ZoneId.systemDefault()) }
                    delay(1_000)
                }
            }
        }
        setContent {
            VoiceClockTheme {
                Scaffold { padding ->
                    val current = snapshot?.pack
                    val voices = current?.voices.orEmpty().associateBy { it.id }
                    val canRing = exactAllowed && notificationAllowed && !paused
                    LazyColumn(
                        modifier = Modifier.fillMaxSize().padding(padding),
                        contentPadding = PaddingValues(20.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        item {
                            Text("Voice Clock", style = MaterialTheme.typography.headlineMedium)
                            Text(current?.name ?: "Voice Clock Packを取り込んでください")
                        }
                        item {
                            val upcoming = next
                            val upcomingText = when {
                                paused -> "一時停止中"
                                !canRing -> "アラームの権限を確認してください"
                                upcoming == null -> "予定されているアラームはありません"
                                else -> upcoming.instant.atZone(ZoneId.systemDefault())
                                    .format(DateTimeFormatter.ofPattern("M月d日 HH:mm"))
                            }
                            Card {
                                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Text("次のアラーム", style = MaterialTheme.typography.titleMedium)
                                    Text(upcomingText)
                                    if (upcoming != null && canRing) {
                                        upcoming.occurrences.forEach { Text("${it.alarm.name} · ${it.voice.name}") }
                                    }
                                }
                            }
                        }
                        item {
                            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                Button(enabled = !busy && pendingImport == null, onClick = {
                                    filePicker.launch(arrayOf("application/zip", "application/octet-stream", "application/x-zip-compressed"))
                                }) { Text("パックを取り込む") }
                                if (current != null) {
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                        OutlinedButton(enabled = !busy, onClick = ::togglePaused) {
                                            Text(if (paused) "再開" else "一時停止")
                                        }
                                        OutlinedButton(onClick = ::stopPlayback) { Text("再生を停止") }
                                    }
                                }
                                if (!exactAllowed) {
                                    TextButton(onClick = ::openAlarmSettings) { Text("正確なアラームを許可") }
                                }
                                if (!notificationAllowed) {
                                    TextButton(onClick = ::requestNotifications) { Text("通知を許可") }
                                }
                                status?.let { Text(it) }
                            }
                        }
                        if (current != null) {
                            item { Text("アラーム", style = MaterialTheme.typography.titleLarge) }
                            items(current.alarms.sortedWith(compareBy({ it.time }, { it.id })), key = { "alarm-${it.id}" }) { alarm ->
                                Card {
                                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                        Text("${alarm.time}  ${alarm.name}", style = MaterialTheme.typography.titleMedium)
                                        val mode = if (alarm.repeatUntilStopped) "停止まで繰り返し" else "1回再生"
                                        val enabled = if (alarm.enabled) "有効" else "無効"
                                        Text("$enabled · $mode · 音量 ${alarm.volume}%")
                                        alarm.days.forEach { day ->
                                            val weekday = WEEKDAYS[day.isoDay.toInt() - 1]
                                            val name = day.configuredVoiceId?.let { voices[it]?.name } ?: "停止"
                                            Text("$weekday  $name")
                                        }
                                    }
                                }
                            }
                            item { Text("音声", style = MaterialTheme.typography.titleLarge) }
                            items(current.voices, key = { "voice-${it.id}" }) { voice ->
                                Card {
                                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                        Text(voice.name, style = MaterialTheme.typography.titleMedium)
                                        Text(voice.text)
                                        Text("スタイルID ${voice.styleId} · 話速 ${voice.speed}")
                                        voice.synthesis?.let {
                                            Text("音高 ${it.pitch} · 抑揚 ${it.intonation} · 合成音量 ${it.volume}")
                                            Text("無音 前 ${it.preSilence}秒 · 後 ${it.postSilence}秒")
                                        }
                                    }
                                }
                            }
                            if (current.credits.isNotEmpty()) {
                                item { Text(current.credits.joinToString("\n")) }
                            }
                        }
                    }
                    pendingImport?.let { staged ->
                        AlertDialog(
                            onDismissRequest = ::dismissImport,
                            title = { Text("プロジェクトを切り替えますか？") },
                            text = { Text("「${staged.pack.name}」の音声と予定に置き換わります。") },
                            confirmButton = { TextButton(onClick = {
                                pendingImport = null
                                activate(staged)
                            }) { Text("切り替える") } },
                            dismissButton = { TextButton(onClick = ::dismissImport) { Text("取消") } },
                        )
                    }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        refresh()
    }

    private fun refresh() {
        exactAllowed = scheduler.exactAllowed()
        notificationAllowed = scheduler.notificationAllowed()
        lifecycleScope.launch {
            try {
                val current = withContext(Dispatchers.IO) {
                    scheduler.reschedule()
                    store.current()
                }
                if (current == null || current.generation == store.generation) {
                    snapshot = current
                    paused = store.paused
                    next = current?.let { nextBatch(it.pack, Instant.now(), ZoneId.systemDefault()) }
                }
            } catch (error: Exception) {
                status = error.message ?: "プロジェクトを開けません"
            }
        }
    }

    private fun import(uri: Uri) {
        busy = true
        status = null
        lifecycleScope.launch {
            try {
                val (staged, active) = withContext(Dispatchers.IO) {
                    val active = store.current()
                    store.stage(uri) to active
                }
                if (active != null && active.pack.projectId != staged.pack.projectId) {
                    pendingImport = staged
                } else {
                    activate(staged)
                    return@launch
                }
            } catch (error: Exception) {
                status = "取り込み失敗 · ${error.message.orEmpty()}"
            }
            busy = false
        }
    }

    private fun activate(staged: StagedPack) {
        busy = true
        lifecycleScope.launch {
            try {
                snapshot = withContext(Dispatchers.IO) { store.activate(staged) }
                stopPlayback()
                status = "「${staged.pack.name}」を取り込みました"
            } catch (error: Exception) {
                status = "取り込み失敗 · ${error.message.orEmpty()}"
            } finally {
                busy = false
                refresh()
            }
        }
    }

    private fun dismissImport() {
        val staged = pendingImport ?: return
        pendingImport = null
        lifecycleScope.launch(Dispatchers.IO) { staged.directory.deleteRecursively() }
    }

    private fun togglePaused() {
        busy = true
        lifecycleScope.launch {
            try {
                withContext(Dispatchers.IO) { store.setPaused(!paused) }
                paused = store.paused
                if (paused) stopPlayback()
                status = null
            } catch (error: Exception) {
                status = error.message
            } finally {
                busy = false
                refresh()
            }
        }
    }

    private fun stopPlayback() {
        stopService(Intent(this, PlaybackService::class.java))
    }

    private fun openAlarmSettings() {
        if (Build.VERSION.SDK_INT >= 31) {
            startActivity(Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:$packageName")))
        }
    }

    private fun requestNotifications() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
            != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            openNotificationSettings()
        }
    }

    private fun openNotificationSettings() {
        startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName))
    }

    private companion object {
        val WEEKDAYS = listOf("月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日")
    }
}
