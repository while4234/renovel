package com.while4234.renovel.mobilebridge

import android.app.Activity
import android.os.Build
import android.provider.Settings
import android.webkit.WebView
import android.content.Context
import android.content.ComponentCallbacks2
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.net.wifi.WifiManager
import android.provider.OpenableColumns
import android.provider.DocumentsContract
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.content.res.Configuration
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URI
import java.security.KeyStore
import java.security.MessageDigest
import java.util.concurrent.Executors
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

private const val MAX_DOCUMENT_BYTES = 50L * 1024L * 1024L
private const val MAX_PROJECT_ARCHIVE_BYTES = 2L * 1024L * 1024L * 1024L
private val PROJECT_ARCHIVE_PATH = Regex("^/api/project-archives/[0-9a-f-]{36}/download$")
private const val KEYSTORE = "AndroidKeyStore"
private const val KEY_ALIAS = "renovel-credentials-v1"
private const val PREFS = "renovel-secure-credentials"
private val OPAQUE_HEX_COLOR = Regex("^#[0-9A-Fa-f]{6}$")

@InvokeArg
class CreateDocumentArgs {
    var fileName: String? = null
    var mimeType: String? = null
}

@InvokeArg
class SaveProjectArchiveArgs {
    lateinit var fileName: String
    lateinit var url: String
}

@InvokeArg
class OpenDocumentArgs {
    var mimeType: String? = null
}

@InvokeArg
class UriArgs {
    lateinit var uri: String
}

@InvokeArg
class WriteDocumentArgs {
    lateinit var uri: String
    lateinit var contentBase64: String
}

@InvokeArg
class CredentialArgs {
    lateinit var credentialRef: String
    var secret: String? = null
}

@InvokeArg
class AppearanceArgs {
    lateinit var tone: String
    var background: String? = null
}

@InvokeArg
class CreationWorkArgs { var count: Int = 0 }

@TauriPlugin
class RenovelMobileBridgePlugin(private val activity: Activity) : Plugin(activity) {
    private val updateInstaller = UpdateInstaller(activity)

    override fun load(webView: WebView) { CreationService.attach(webView) }

    @Command
    fun setCreationWork(invoke: Invoke) {
        val count = invoke.parseArgs(CreationWorkArgs::class.java).count
        activity.runOnUiThread {
            CreationService.update(activity.applicationContext, count) { error ->
                if (error == null) invoke.resolve(JSObject()) else invoke.reject(error)
            }
        }
    }

    @Command
    fun creationStatus(invoke: Invoke) {
        activity.runOnUiThread { invoke.resolve(CreationService.status(activity)) }
    }

    @Command
    fun openCreationBatterySettings(invoke: Invoke) {
        openCreationSettings(invoke, Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
    }

    @Command
    fun openCreationNotificationSettings(invoke: Invoke) {
        val intent = if (Build.VERSION.SDK_INT >= 26) Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
            .putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)
        else Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${activity.packageName}"))
        openCreationSettings(invoke, intent)
    }

    private fun openCreationSettings(invoke: Invoke, intent: Intent) {
        activity.runOnUiThread {
            try { activity.startActivity(intent); invoke.resolve(JSObject()) }
            catch (error: Exception) { invoke.reject("无法打开系统设置：${error.message}") }
        }
    }


    @Command
    fun validateUpdatePackage(invoke: Invoke) {
        val args = invoke.parseArgs(UpdatePackageArgs::class.java)
        executor.execute {
            try { updateInstaller.validate(args); invoke.resolve(JSObject()) }
            catch (error: Exception) { invoke.reject(error.message ?: "更新包验证失败") }
        }
    }

    @Command
    fun installUpdatePackage(invoke: Invoke) {
        val args = invoke.parseArgs(UpdatePackageArgs::class.java)
        executor.execute {
            try { updateInstaller.install(args); invoke.resolve(JSObject()) }
            catch (error: Exception) { invoke.reject(error.message ?: "无法安装更新") }
        }
    }

    @Command
    fun getUpdateInstallStatus(invoke: Invoke) { invoke.resolve(updateInstaller.status()) }

    @Command
    fun openExternalSource(invoke: Invoke) {
        val uri = Uri.parse(invoke.parseArgs(UriArgs::class.java).uri)
        if (uri.scheme != "https") { invoke.reject("只支持 HTTPS 官方来源"); return }
        activity.runOnUiThread {
            try {
                activity.startActivity(Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE))
                invoke.resolve(JSObject())
            } catch (error: Exception) { invoke.reject("无法打开系统浏览器：${error.message}") }
        }
    }
    @Command
    fun startListening(invoke: Invoke) {
        try {
            androidx.core.content.ContextCompat.startForegroundService(activity, Intent(activity, ListeningService::class.java))
            invoke.resolve(JSObject())
        } catch (error: Exception) { invoke.reject("无法启动后台听书：${error.message}") }
    }
    private val executor = Executors.newSingleThreadExecutor()
    private var syncMulticastLock: WifiManager.MulticastLock? = null
    private val memoryCallbacks = object : ComponentCallbacks2 {
        override fun onConfigurationChanged(newConfig: Configuration) = Unit
        override fun onLowMemory() = emitLifecycle("low_memory")
        override fun onTrimMemory(level: Int) {
            if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) emitLifecycle("low_memory")
        }
    }

    init {
        activity.application.registerComponentCallbacks(memoryCallbacks)
    }

    @Command
    fun openDocument(invoke: Invoke) {
        val args = invoke.parseArgs(OpenDocumentArgs::class.java)
        val mimeType = args.mimeType?.ifBlank { "text/plain" } ?: "text/plain"
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = mimeType
            if (mimeType == "*/*") {
                putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("text/plain", "text/*", "application/json", "application/*+json"))
            }
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        }
        startActivityForResult(invoke, intent, "openDocumentResult")
    }

    @ActivityCallback
    fun openDocumentResult(invoke: Invoke, result: androidx.activity.result.ActivityResult) {
        try {
            if (result.resultCode != Activity.RESULT_OK || result.data?.data == null) {
                invoke.reject("document picker cancelled")
                return
            }
            val uri = result.data!!.data!!
            val flags = result.data!!.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            val persisted = try {
                activity.contentResolver.takePersistableUriPermission(uri, flags)
                true
            } catch (_: SecurityException) {
                false
            }
            invoke.resolve(documentJson(uri, persisted))
        } catch (error: Exception) {
            invoke.reject(error.message ?: "unable to open document")
        }
    }

    @Command
    fun readDocument(invoke: Invoke) {
        val args = invoke.parseArgs(UriArgs::class.java)
        val uri = checkedContentUri(args.uri)
        executor.execute {
            try {
                val bytes = readBounded(uri)
                val result = documentJson(uri, hasPersistedPermission(uri)).apply {
                    put("contentBase64", Base64.encodeToString(bytes, Base64.NO_WRAP))
                    put("byteLen", bytes.size)
                }
                invoke.resolve(result)
            } catch (error: Exception) {
                invoke.reject(error.message ?: "unable to read document")
            }
        }
    }

    @Command
    fun createDocument(invoke: Invoke) {
        val args = invoke.parseArgs(CreateDocumentArgs::class.java)
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = args.mimeType?.ifBlank { "application/octet-stream" } ?: "application/octet-stream"
            putExtra(Intent.EXTRA_TITLE, safeFileName(args.fileName ?: "renovel-export.txt"))
            addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        }
        startActivityForResult(invoke, intent, "createDocumentResult")
    }

    @ActivityCallback
    fun createDocumentResult(invoke: Invoke, result: androidx.activity.result.ActivityResult) {
        try {
            if (result.resultCode != Activity.RESULT_OK || result.data?.data == null) {
                invoke.reject("save destination cancelled")
                return
            }
            val uri = result.data!!.data!!
            val flags = result.data!!.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            val persisted = try {
                activity.contentResolver.takePersistableUriPermission(uri, flags)
                true
            } catch (_: SecurityException) {
                false
            }
            invoke.resolve(documentJson(uri, persisted))
        } catch (error: Exception) {
            invoke.reject(error.message ?: "unable to create document")
        }
    }

    @Command
    fun writeDocument(invoke: Invoke) {
        val args = invoke.parseArgs(WriteDocumentArgs::class.java)
        val uri = checkedContentUri(args.uri)
        executor.execute {
            try {
                val bytes = Base64.decode(args.contentBase64, Base64.DEFAULT)
                if (bytes.size > MAX_DOCUMENT_BYTES) throw IllegalArgumentException("export exceeds 50 MiB mobile limit")
                activity.contentResolver.openOutputStream(uri, "wt")?.use { output ->
                    output.write(bytes)
                    output.flush()
                } ?: throw IllegalStateException("selected destination cannot be written")
                val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
                val result = JSObject().apply {
                    put("uri", uri.toString())
                    put("byteLen", bytes.size)
                    put("sha256", digest.joinToString("") { byte -> "%02x".format(byte.toInt() and 0xff) })
                }
                invoke.resolve(result)
            } catch (error: Exception) {
                invoke.reject(error.message ?: "unable to write document")
            }
        }
    }

    @Command
    fun saveProjectArchive(invoke: Invoke) {
        val args = invoke.parseArgs(SaveProjectArchiveArgs::class.java)
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/zip"
            putExtra(Intent.EXTRA_TITLE, safeFileName(args.fileName))
            addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        }
        startActivityForResult(invoke, intent, "saveProjectArchiveResult")
    }

    @ActivityCallback
    fun saveProjectArchiveResult(invoke: Invoke, result: androidx.activity.result.ActivityResult) {
        val destination = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || destination == null) {
            invoke.resolve(JSObject().apply { put("saved", false) })
            return
        }
        executor.execute {
            try {
                val args = invoke.parseArgs(SaveProjectArchiveArgs::class.java)
                streamProjectArchive(args.url, checkedContentUri(destination.toString()))
                invoke.resolve(JSObject().apply { put("saved", true) })
            } catch (error: Exception) {
                runCatching { DocumentsContract.deleteDocument(activity.contentResolver, destination) }
                invoke.reject(error.message ?: "保存项目包失败。")
            }
        }
    }

    private fun streamProjectArchive(url: String, uri: Uri) {
        val source = URI(url)
        require(source.scheme == "http" && source.host == "127.0.0.1" && source.port in 1..65535 &&
            source.rawUserInfo == null && source.rawQuery == null && source.rawFragment == null &&
            PROJECT_ARCHIVE_PATH.matches(source.rawPath)) { "本地项目包下载地址无效。" }
        val connection = source.toURL().openConnection(Proxy.NO_PROXY) as HttpURLConnection
        try {
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 15_000
            connection.readTimeout = 60_000
            check(connection.responseCode == HttpURLConnection.HTTP_OK) { "项目包链接已过期或无法读取，请重新导出。" }
            val expected = connection.getHeaderField("Content-Length")?.toLongOrNull()
            check(expected != null && expected in 1..MAX_PROJECT_ARCHIVE_BYTES) { "项目包大小无效。" }
            connection.inputStream.use { input ->
                activity.contentResolver.openOutputStream(uri, "wt")?.use { output ->
                    val buffer = ByteArray(64 * 1024)
                    var remaining = expected
                    while (true) {
                        val count = input.read(buffer)
                        if (count == -1) break
                        remaining -= count
                        check(remaining >= 0) { "项目包大小校验失败。" }
                        output.write(buffer, 0, count)
                    }
                    check(remaining == 0L) { "项目包下载不完整，请重试。" }
                } ?: error("无法写入所选位置。")
            }
        } finally {
            connection.disconnect()
        }
    }

    @Command
    fun setCredential(invoke: Invoke) {
        val args = invoke.parseArgs(CredentialArgs::class.java)
        executor.execute {
            try {
                require(args.credentialRef.isNotBlank()) { "credential reference cannot be empty" }
                val secret = args.secret?.takeIf { it.isNotEmpty() } ?: throw IllegalArgumentException("credential value cannot be empty")
                val encoded = encrypt(secret.toByteArray(Charsets.UTF_8))
                val persisted = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                    .edit()
                    .putString(args.credentialRef, encoded)
                    .commit()
                check(persisted) { "unable to persist credential" }
                invoke.resolve(JSObject().apply { put("present", true) })
            } catch (error: Exception) {
                invoke.reject(error.message ?: "unable to store credential")
            }
        }
    }

    @Command
    fun getCredential(invoke: Invoke) {
        val args = invoke.parseArgs(CredentialArgs::class.java)
        executor.execute {
            try {
                val encoded = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(args.credentialRef, null)
                if (encoded == null) {
                    invoke.resolve()
                } else {
                    invoke.resolveObject(String(decrypt(encoded), Charsets.UTF_8))
                }
            } catch (error: Exception) {
                invoke.reject(error.message ?: "unable to read credential")
            }
        }
    }

    @Command
    fun deleteCredential(invoke: Invoke) {
        val args = invoke.parseArgs(CredentialArgs::class.java)
        try {
            require(args.credentialRef.isNotBlank()) { "credential reference cannot be empty" }
            val deleted = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit()
                .remove(args.credentialRef)
                .commit()
            check(deleted) { "unable to delete credential" }
            invoke.resolve(JSObject().apply { put("present", false) })
        } catch (error: Exception) {
            invoke.reject(error.message ?: "unable to delete credential")
        }
    }

    @Command
    fun acquireSyncMulticastLock(invoke: Invoke) {
        try {
            val wifi = activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
            if (syncMulticastLock?.isHeld != true) {
                syncMulticastLock = wifi.createMulticastLock("renovel-sync").apply {
                    setReferenceCounted(false)
                    acquire()
                }
            }
            invoke.resolve(JSObject().apply { put("held", true) })
        } catch (error: Exception) {
            invoke.reject(error.message ?: "unable to acquire Wi-Fi multicast lock")
        }
    }

    @Command
    fun releaseSyncMulticastLock(invoke: Invoke) {
        try {
            syncMulticastLock?.takeIf { it.isHeld }?.release()
            syncMulticastLock = null
            invoke.resolve(JSObject().apply { put("held", false) })
        } catch (error: Exception) {
            invoke.reject(error.message ?: "unable to release Wi-Fi multicast lock")
        }
    }

    @Command
    fun setAppearance(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(AppearanceArgs::class.java)
            val lightSystemBars = when (args.tone) {
                "light" -> true
                "dark" -> false
                else -> throw IllegalArgumentException("appearance tone must be light or dark")
            }
            val background = args.background?.let { value ->
                require(OPAQUE_HEX_COLOR.matches(value)) {
                    "appearance background must be an opaque #RRGGBB color"
                }
                Color.parseColor(value)
            }

            val window = activity.window
            if (background != null) {
                window.statusBarColor = background
                window.navigationBarColor = background
            }
            val controller: WindowInsetsControllerCompat =
                WindowCompat.getInsetsController(window, window.decorView)
            controller.isAppearanceLightStatusBars = lightSystemBars
            controller.isAppearanceLightNavigationBars = lightSystemBars
            invoke.resolve()
        } catch (error: Exception) {
            invoke.reject(error.message ?: "unable to update system bar appearance")
        }
    }

    override fun onPause() { emitLifecycle("background"); CreationService.backgrounded() }
    override fun onResume() { emitLifecycle("foreground"); CreationService.resumed(activity.applicationContext) }
    override fun onStop() { emitLifecycle("background"); CreationService.backgrounded() }
    override fun onDestroy() {
        syncMulticastLock?.takeIf { it.isHeld }?.release()
        syncMulticastLock = null
        activity.application.unregisterComponentCallbacks(memoryCallbacks)
        executor.shutdown()
        super.onDestroy()
    }

    private fun emitLifecycle(state: String) {
        trigger("mobile-lifecycle", JSObject().apply { put("state", state) })
    }

    private fun checkedContentUri(value: String): Uri {
        val uri = Uri.parse(value)
        require(uri.scheme == "content") { "only content:// document URIs are accepted" }
        return uri
    }

    private fun readBounded(uri: Uri): ByteArray {
        val output = ByteArrayOutputStream()
        activity.contentResolver.openInputStream(uri)?.use { input ->
            val buffer = ByteArray(16 * 1024)
            var total = 0L
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                total += count
                if (total > MAX_DOCUMENT_BYTES) throw IllegalArgumentException("document exceeds 50 MiB mobile limit")
                output.write(buffer, 0, count)
            }
        } ?: throw IllegalStateException("selected document cannot be read")
        return output.toByteArray()
    }

    private fun documentJson(uri: Uri, persisted: Boolean): JSObject {
        val name = activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        } ?: "renovel-document.txt"
        return JSObject().apply {
            put("uri", uri.toString())
            put("displayName", name)
            put("byteLen", 0)
            put("persisted", persisted)
        }
    }

    private fun hasPersistedPermission(uri: Uri): Boolean = activity.contentResolver.persistedUriPermissions.any { it.uri == uri }
    private fun safeFileName(value: String): String = value.replace(Regex("[\\\\/:*?\"<>|]"), "_").ifBlank { "renovel-export.txt" }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        val existing = store.getKey(KEY_ALIAS, null) as? SecretKey
        if (existing != null) return existing
        val generator = KeyGenerator.getInstance("AES", KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    private fun encrypt(value: ByteArray): String {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val payload = cipher.iv + cipher.doFinal(value)
        return Base64.encodeToString(payload, Base64.NO_WRAP)
    }

    private fun decrypt(value: String): ByteArray {
        val payload = Base64.decode(value, Base64.DEFAULT)
        require(payload.size > 12) { "stored credential is invalid" }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, payload.copyOfRange(0, 12)))
        return cipher.doFinal(payload.copyOfRange(12, payload.size))
    }
}
