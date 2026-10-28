package com.while4234.renovel.mobilebridge

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import app.tauri.annotation.InvokeArg
import app.tauri.plugin.JSObject
import java.io.File
import java.security.MessageDigest

@InvokeArg
class UpdatePackageArgs {
    lateinit var path: String
    lateinit var version: String
    var versionCode: Long = 0
    lateinit var sha256: String
}

private const val UPDATE_PREFS = "renovel-app-update"

internal fun updateInstallState(context: Context, state: String, message: String) {
    check(context.getSharedPreferences(UPDATE_PREFS, Context.MODE_PRIVATE).edit()
        .putString("state", state).putString("message", message).commit()) { "无法保存安装状态" }
}

class UpdateInstaller(private val activity: Activity) {
    @Suppress("DEPRECATION")
    private fun signers(info: PackageInfo): Set<String> {
        val signatures = if (Build.VERSION.SDK_INT >= 28) info.signingInfo?.apkContentsSigners else info.signatures
        return signatures?.map { signature ->
            MessageDigest.getInstance("SHA-256").digest(signature.toByteArray()).joinToString("") { "%02x".format(it) }
        }?.toSet() ?: emptySet()
    }

    @Suppress("DEPRECATION")
    private fun code(info: PackageInfo): Long = if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()

    @Suppress("DEPRECATION")
    fun validate(args: UpdatePackageArgs): File {
        val root = File(activity.cacheDir, "app-updates").canonicalFile
        val file = File(args.path).canonicalFile
        require(file.parentFile == root && file.name in setOf("update.apk", "download.part")) { "更新文件不在应用缓存中" }
        require(file.isFile && file.length() in 1..(512L * 1024 * 1024)) { "更新包不存在或大小无效" }
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) { val count = input.read(buffer); if (count < 0) break; digest.update(buffer, 0, count) }
        }
        require(digest.digest().joinToString("") { "%02x".format(it) } == args.sha256) { "APK 完整性验证失败，请重新下载" }
        val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES
        val installed = activity.packageManager.getPackageInfo(activity.packageName, flags)
        val archive = activity.packageManager.getPackageArchiveInfo(file.path, flags) ?: error("APK 无法解析")
        require(archive.packageName == activity.packageName) { "APK 包名与当前应用不一致" }
        require(code(archive) == args.versionCode && archive.versionName == args.version) { "APK 实际版本与发布信息不一致" }
        require(code(archive) > code(installed)) { "更新版本必须高于当前版本" }
        val existingSigners = signers(installed)
        require(existingSigners.isNotEmpty() && existingSigners == signers(archive)) { "APK 签名与已安装应用不一致，已拒绝更新" }
        return file
    }

    fun install(args: UpdatePackageArgs) {
        val file = validate(args)
        if (Build.VERSION.SDK_INT >= 26 && !activity.packageManager.canRequestPackageInstalls()) {
            updateInstallState(activity, "permission", "请允许 RENovel 安装应用，返回后再次点击安装更新")
            activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}")))
            return
        }
        val installer = activity.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(activity.packageName)
            setSize(file.length())
            if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
        }
        val sessionId = installer.createSession(params)
        try {
            installer.openSession(sessionId).use { session ->
                file.inputStream().use { input ->
                    session.openWrite("base.apk", 0, file.length()).use { output -> input.copyTo(output); session.fsync(output) }
                }
                val intent = Intent(activity, UpdateInstallReceiver::class.java).setAction("${activity.packageName}.UPDATE_RESULT")
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                val pending = PendingIntent.getBroadcast(activity, sessionId, intent, flags)
                updateInstallState(activity, "installing", "请在系统安装界面确认更新")
                session.commit(pending.intentSender)
            }
        } catch (error: Exception) {
            installer.abandonSession(sessionId)
            updateInstallState(activity, "ready", "安装未完成，可以重试")
            throw error
        }
    }

    fun status(): JSObject {
        val prefs = activity.getSharedPreferences(UPDATE_PREFS, Context.MODE_PRIVATE)
        val state = prefs.getString("state", "ready") ?: "ready"
        return JSObject().put("state", if (state == "permission") "ready" else state)
            .put("message", prefs.getString("message", "更新包已验证，可安装") ?: "") as JSObject
    }
}

class UpdateInstallReceiver : BroadcastReceiver() {
    @Suppress("DEPRECATION")
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirmation = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                    else intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
                try {
                    requireNotNull(confirmation) { "系统未提供安装确认界面" }
                    context.startActivity(confirmation.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                } catch (_: Exception) { updateInstallState(context, "ready", "无法打开系统安装界面，请返回应用重试") }
            }
            PackageInstaller.STATUS_SUCCESS -> updateInstallState(context, "completed", "更新安装完成，请打开新版应用")
            PackageInstaller.STATUS_FAILURE_ABORTED -> updateInstallState(context, "ready", "已取消安装，可再次点击安装更新")
            else -> updateInstallState(context, "ready", "系统未能安装更新，请检查空间或系统安装限制后重试")
        }
    }
}
