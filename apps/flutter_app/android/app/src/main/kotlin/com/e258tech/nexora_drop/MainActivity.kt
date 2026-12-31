package com.e258tech.nexora_drop

import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.IOException
import java.util.UUID
import java.util.concurrent.Executors

/** Liga o Flutter às Transferências do Android e ao menu Partilhar. */
class MainActivity : FlutterActivity() {
    private val worker = Executors.newSingleThreadExecutor()
    private var channel: MethodChannel? = null
    private var shared: List<Uri> = emptyList()
    private var announcements: WifiManager.MulticastLock? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        // Depois de rodar ou de voltar da lista de recentes, o mesmo pedido já foi tratado.
        val replayed = savedInstanceState != null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (!replayed) shared = sharedUris(intent)
        super.onCreate(savedInstanceState)
    }

    /** Alguns telemóveis descartam os anúncios da rede sem esta autorização, que gasta bateria. */
    override fun onStart() {
        super.onStart()
        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
        announcements = wifi.createMulticastLock("nexora-drop").apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    override fun onStop() {
        announcements?.release()
        announcements = null
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        val uris = sharedUris(intent)
        if (uris.isEmpty()) return
        shared = uris
        channel?.invokeMethod("shared", null)
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        channel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "nexora/files").apply {
            setMethodCallHandler { call, result ->
                when (call.method) {
                    "publicDownloads" -> result.success(Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)
                    "save" -> background(result) {
                        save(File(call.argument<String>("source")!!), call.argument("path")!!, call.argument("type")!!)
                    }
                    "takeShared" -> {
                        val uris = shared
                        shared = emptyList()
                        background(result) { uris.mapNotNull(::copyShared) }
                    }
                    "open" -> result.success(open(call.argument("location")!!, call.argument("type")!!))
                    else -> result.notImplemented()
                }
            }
        }
    }

    override fun onDestroy() {
        worker.shutdown()
        super.onDestroy()
    }

    private fun background(result: MethodChannel.Result, work: () -> Any?) {
        worker.execute {
            val outcome = runCatching(work)
            runOnUiThread {
                outcome.fold(result::success) { result.error("io", it.message, null) }
            }
        }
    }

    /** Copia para Transferências/Nexora Drop. O sistema acrescenta um número se o nome já existir. */
    private fun save(source: File, path: String, type: String): String {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) throw IOException("precisa do Android 10")
        val folder = listOf(Environment.DIRECTORY_DOWNLOADS, "Nexora Drop") + path.split('/').dropLast(1)
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, path.substringAfterLast('/'))
            put(MediaStore.MediaColumns.MIME_TYPE, type.ifEmpty { "application/octet-stream" })
            put(MediaStore.MediaColumns.RELATIVE_PATH, folder.joinToString("/"))
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
            ?: throw IOException("sem acesso às Transferências")
        try {
            val out = contentResolver.openOutputStream(uri) ?: throw IOException("não foi possível escrever")
            out.use { target -> source.inputStream().use { it.copyTo(target, 1 shl 20) } }
            contentResolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            contentResolver.delete(uri, null, null)
            throw e
        }
        source.delete()
        return uri.toString()
    }

    private fun sharedUris(intent: Intent): List<Uri> {
        val uris = when (intent.action) {
            Intent.ACTION_SEND -> listOfNotNull(@Suppress("DEPRECATION") intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
            Intent.ACTION_SEND_MULTIPLE ->
                @Suppress("DEPRECATION") intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
            else -> emptyList()
        }
        // Só conteúdo de outras aplicações: um file:// ou o nosso próprio fornecedor podia expor ficheiros privados.
        return uris.filter { it.scheme == "content" && it.authority?.startsWith(packageName) != true }
    }

    /** O acesso ao conteúdo partilhado acaba com a actividade, por isso guarda-se uma cópia temporária. */
    private fun copyShared(uri: Uri): Map<String, Any>? = try {
        val name = contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: "ficheiro"
        val folder = File(cacheDir, "shared").apply { mkdirs() }
        val file = File(folder, UUID.randomUUID().toString())
        contentResolver.openInputStream(uri)?.use { input -> file.outputStream().use { input.copyTo(it, 1 shl 20) } }
        if (file.exists()) {
            mapOf("path" to file.path, "name" to name, "type" to (contentResolver.getType(uri) ?: ""))
        } else {
            null
        }
    } catch (e: Exception) {
        null
    }

    private fun open(location: String, type: String): Boolean {
        val uri = Uri.parse(location)
        if (uri.scheme != "content") return false
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, type.ifEmpty { contentResolver.getType(uri) ?: "*/*" })
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            startActivity(view)
            true
        } catch (e: ActivityNotFoundException) {
            false
        }
    }
}
