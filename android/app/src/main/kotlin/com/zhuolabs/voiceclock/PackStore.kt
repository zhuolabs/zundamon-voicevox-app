package com.zhuolabs.voiceclock

import android.content.Context
import android.net.Uri
import android.util.AtomicFile
import com.zhuolabs.voiceclock.pack.ClockPack
import com.zhuolabs.voiceclock.pack.importPack
import com.zhuolabs.voiceclock.pack.maxPackBytes
import com.zhuolabs.voiceclock.pack.openPack
import java.io.File
import java.io.IOException
import java.util.UUID
import org.json.JSONObject

internal data class Snapshot(val directory: File, val pack: ClockPack, val generation: String)
internal data class StagedPack(val directory: File, val pack: ClockPack)

internal class PackStore(private val context: Context) {
    private val root = File(context.filesDir, "packs")
    private val stateFile = AtomicFile(File(context.filesDir, "clock-state.json"))

    private data class State(val active: String?, val generation: String, val paused: Boolean)

    val paused: Boolean get() = synchronized(lock) { readState().paused }
    val generation: String get() = synchronized(lock) { readState().generation }

    fun current(): Snapshot? = synchronized(lock) {
        val state = readState()
        val id = state.active ?: return null
        val directory = File(root, id)
        Snapshot(directory, openPack(File(directory, "manifest.json").path), state.generation)
    }

    fun stage(uri: Uri): StagedPack {
        check(root.isDirectory || root.mkdirs()) { "保存先を作成できません" }
        val stage = File(root, UUID.randomUUID().toString())
        check(stage.mkdir()) { "展開先を作成できません" }
        val archive = File(stage, "incoming.zip")
        try {
            val source = context.contentResolver.openInputStream(uri)
                ?: throw IOException("選択したファイルを読み込めません")
            source.use { input ->
                archive.outputStream().use { output ->
                    val limit = maxPackBytes().toLong()
                    val buffer = ByteArray(64 * 1024)
                    var total = 0L
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        total += count
                        require(total <= limit) { "パックが大きすぎます" }
                        output.write(buffer, 0, count)
                    }
                }
            }
            val pack = importPack(archive.path, stage.path)
            check(archive.delete()) { "一時ファイルを削除できません" }
            return StagedPack(stage, pack)
        } catch (error: Exception) {
            stage.deleteRecursively()
            throw error
        }
    }

    fun activate(staged: StagedPack): Snapshot = synchronized(lock) {
        val previous = readState()
        val active = previous.copy(active = staged.directory.name, generation = UUID.randomUUID().toString())
        saveState(active)
        previous.active?.let { name ->
            if (name != staged.directory.name) File(root, name).deleteRecursively()
        }
        Snapshot(staged.directory, staged.pack, active.generation)
    }

    fun setPaused(paused: Boolean) = synchronized(lock) {
        saveState(readState().copy(paused = paused, generation = UUID.randomUUID().toString()))
    }

    private fun readState(): State {
        val bytes = try {
            stateFile.readFully()
        } catch (missing: java.io.FileNotFoundException) {
            if (stateFile.baseFile.exists()) throw missing
            return State(null, "", false)
        }
        val json = JSONObject(bytes.toString(Charsets.UTF_8))
        return State(
            active = json.optString("active").takeIf { it.isNotEmpty() },
            generation = json.getString("generation"),
            paused = json.getBoolean("paused"),
        )
    }

    private fun saveState(state: State) {
        val json = JSONObject().put("active", state.active.orEmpty())
            .put("generation", state.generation).put("paused", state.paused)
        val output = stateFile.startWrite()
        try {
            output.write(json.toString().toByteArray(Charsets.UTF_8))
            output.fd.sync()
        } catch (failure: Exception) {
            stateFile.failWrite(output)
            throw failure
        }
        stateFile.finishWrite(output)
        check(readState() == state) { "パックの状態を保存できません" }
    }

    private companion object {
        val lock = Any()
    }
}
