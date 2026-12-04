package app.aether.android

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.Executors

@InvokeArg
class StartVpnArgs {
    var configPath: String? = ""
    var dataDir: String? = ""
    var mixedPort: Int? = 7892
    var ipv6: Boolean? = false
    var disallowedApps: List<String>? = emptyList()
}

@InvokeArg
class OpenExternalUrlArgs {
    var url: String? = ""
}

@TauriPlugin
class AetherVpnPlugin(private val activity: Activity) : Plugin(activity) {

    private val executor = Executors.newCachedThreadPool()

    @Volatile
    private var pendingStartArgs: StartVpnArgs? = null

    @Volatile
    private var pendingDeepLink: String? = null

    @Volatile
    private var lastHandledIntentRef: Int = 0

    @Volatile
    private var notificationsRequestedOnce = false

    init {
        attachServiceListeners()
        captureDeepLinkIntent(activity.intent)
    }

    override fun load(webView: WebView) {
        super.load(webView)
        MainActivity.registerWebView(webView)
        attachServiceListeners()
        captureDeepLinkIntent(activity.intent)
    }

    @Command
    fun getSafeAreaInsets(invoke: Invoke) {
        val insets = MainActivity.getSafeAreaCssPx()
        val ret = JSObject().apply {
            put("top", insets[0])
            put("right", insets[1])
            put("bottom", insets[2])
            put("left", insets[3])
        }
        invoke.resolve(ret)
    }

    private fun attachServiceListeners() {
        AetherVpnService.setStateListener { state, mixedPort, error ->
            val payload = JSObject().apply {
                put("state", state)
                put("running", state == "connected")
                put("permissionGranted", VpnService.prepare(activity) == null)
                put("mixedPort", mixedPort)
                put("lastError", error)
            }
            trigger("vpn-state-changed", payload)
        }
        AetherVpnService.setLogListener { level, message ->
            val payload = JSObject().apply {
                put("level", level)
                put("message", message)
            }
            trigger("vpn-log", payload)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        captureDeepLinkIntent(intent)
    }

    private fun captureDeepLinkIntent(intent: Intent?) {
        if (intent == null || intent.action != Intent.ACTION_VIEW) return
        val identity = System.identityHashCode(intent)
        if (identity == lastHandledIntentRef) return
        val rawUrl = intent.dataString?.trim().orEmpty()
        if (rawUrl.isEmpty()) return
        val lower = rawUrl.lowercase()
        val isSupported = lower.startsWith("aether://") ||
            lower.startsWith("happ://") ||
            lower.startsWith("v2raytun://") ||
            lower.startsWith("clash://") ||
            lower.startsWith("flclash://")
        if (!isSupported) return

        lastHandledIntentRef = identity
        pendingDeepLink = rawUrl
        val payload = JSObject().apply {
            put("url", rawUrl)
        }
        trigger("deep-link-url", payload)
    }

    @Command
    fun getPendingDeepLink(invoke: Invoke) {
        val url = pendingDeepLink
        pendingDeepLink = null
        val ret = JSObject().apply {
            put("url", url)
        }
        invoke.resolve(ret)
    }

    @Command
    fun checkVpnPermission(invoke: Invoke) {
        val granted = VpnService.prepare(activity) == null
        val notificationsGranted = isNotificationsPermissionGranted()
        val ret = JSObject().apply {
            put("granted", granted)
            put("notificationsGranted", notificationsGranted)
        }
        invoke.resolve(ret)
    }

    @Command
    fun requestVpnPermission(invoke: Invoke) {
        val prepIntent = VpnService.prepare(activity)
        if (prepIntent == null) {
            maybeRequestNotificationsPermission()
            val ret = JSObject().apply {
                put("granted", true)
                put("notificationsGranted", isNotificationsPermissionGranted())
            }
            invoke.resolve(ret)
            return
        }
        startActivityForResult(invoke, prepIntent, "onVpnPermissionResult")
    }

    @ActivityCallback
    fun onVpnPermissionResult(invoke: Invoke, result: ActivityResult) {
        val granted = result.resultCode == Activity.RESULT_OK || VpnService.prepare(activity) == null
        if (granted) {
            maybeRequestNotificationsPermission()
        }
        val ret = JSObject().apply {
            put("granted", granted)
            put("notificationsGranted", isNotificationsPermissionGranted())
        }
        invoke.resolve(ret)
    }

    @Command
    fun startVpn(invoke: Invoke) {
        val args = invoke.parseArgs(StartVpnArgs::class.java)
        val prepIntent = VpnService.prepare(activity)
        if (prepIntent != null) {
            pendingStartArgs = args
            startActivityForResult(invoke, prepIntent, "onStartVpnPermissionResult")
            return
        }
        maybeRequestNotificationsPermission()
        launchAndAwaitVpnStart(invoke, args)
    }

    @ActivityCallback
    fun onStartVpnPermissionResult(invoke: Invoke, result: ActivityResult) {
        val args = pendingStartArgs
        pendingStartArgs = null
        val granted = result.resultCode == Activity.RESULT_OK || VpnService.prepare(activity) == null
        if (!granted || args == null) {
            val ret = JSObject().apply {
                put("started", false)
                put("permissionDenied", true)
                put("state", "disconnected")
                put("mixedPort", args?.mixedPort ?: AetherVpnService.activeMixedPort)
                put("error", "Пользователь отклонил разрешение Android VPN")
            }
            invoke.resolve(ret)
            return
        }
        maybeRequestNotificationsPermission()
        launchAndAwaitVpnStart(invoke, args)
    }

    private fun launchAndAwaitVpnStart(invoke: Invoke, args: StartVpnArgs) {
        val dataDir = args.dataDir.orEmpty().ifBlank { activity.filesDir.absolutePath }
        val configPath = args.configPath.orEmpty().ifBlank { File(dataDir, "config.yaml").absolutePath }
        val requestedPort = args.mixedPort ?: 7892
        val mixedPort = if (requestedPort in 1024..65535) requestedPort else 7892
        val ipv6 = args.ipv6 ?: false
        val disallowedApps = args.disallowedApps.orEmpty()

        AetherVpnService.start(
            activity,
            configPath,
            dataDir,
            mixedPort,
            ipv6,
            disallowedApps
        )

        executor.execute {
            val deadline = System.currentTimeMillis() + 6000L
            while (System.currentTimeMillis() < deadline) {
                val st = AetherVpnService.connectionState
                if (st == "connected" || st == "error") {
                    break
                }
                try {
                    Thread.sleep(100)
                } catch (_: InterruptedException) {
                    break
                }
            }
            val finalState = AetherVpnService.connectionState
            val err = AetherVpnService.lastError
            val ret = JSObject().apply {
                put("started", finalState == "connected")
                put("permissionDenied", false)
                put("state", finalState)
                put("mixedPort", AetherVpnService.activeMixedPort)
                put("error", err)
            }
            invoke.resolve(ret)
        }
    }

    @Command
    fun stopVpn(invoke: Invoke) {
        AetherVpnService.requestStop(activity)
        executor.execute {
            val deadline = System.currentTimeMillis() + 3500L
            while (System.currentTimeMillis() < deadline) {
                if (AetherVpnService.connectionState == "disconnected") {
                    break
                }
                try {
                    Thread.sleep(80)
                } catch (_: InterruptedException) {
                    break
                }
            }
            val ret = JSObject().apply {
                put("stopped", AetherVpnService.connectionState != "connected")
                put("state", AetherVpnService.connectionState)
            }
            invoke.resolve(ret)
        }
    }

    @Command
    fun getVpnStatus(invoke: Invoke) {
        val st = AetherVpnService.connectionState
        val ret = JSObject().apply {
            put("state", st)
            put("running", st == "connected")
            put("permissionGranted", VpnService.prepare(activity) == null)
            put("mixedPort", AetherVpnService.activeMixedPort)
            put("lastError", AetherVpnService.lastError)
        }
        invoke.resolve(ret)
    }

    @Command
    fun getInstalledApps(invoke: Invoke) {
        executor.execute {
            try {
                val pm = activity.packageManager
                val installed = pm.getInstalledApplications(PackageManager.GET_META_DATA)
                data class AppRow(val name: String, val packageName: String, val isSystem: Boolean)

                val list = installed.mapNotNull { info ->
                    if (info.packageName == activity.packageName) return@mapNotNull null
                    val isSys = (info.flags and ApplicationInfo.FLAG_SYSTEM) != 0 &&
                        (info.flags and ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) == 0
                    val hasLauncher = pm.getLaunchIntentForPackage(info.packageName) != null
                    if (isSys && !hasLauncher) return@mapNotNull null
                    val label = try {
                        pm.getApplicationLabel(info).toString().trim().ifEmpty { info.packageName }
                    } catch (_: Exception) {
                        info.packageName
                    }
                    AppRow(label, info.packageName, isSys)
                }.sortedWith(compareBy<AppRow>({ it.isSystem }, { it.name.lowercase() }))

                val arr = JSArray()
                for (item in list) {
                    arr.put(
                        JSObject().apply {
                            put("name", item.name)
                            put("packageName", item.packageName)
                            put("isSystem", item.isSystem)
                        }
                    )
                }
                val ret = JSObject().apply {
                    put("apps", arr)
                }
                invoke.resolve(ret)
            } catch (e: Exception) {
                invoke.reject("Не удалось получить список установленных приложений: ${e.message}")
            }
        }
    }

    @Command
    fun openExternalUrl(invoke: Invoke) {
        val args = invoke.parseArgs(OpenExternalUrlArgs::class.java)
        val trimmed = args.url.orEmpty().trim()
        val hasBadChars = trimmed.any {
            it.isISOControl() || it.isWhitespace() || it in charArrayOf('&', '|', ';', '"', '\'', '<', '>', '`', '$')
        }
        if (!trimmed.startsWith("https://") || trimmed.length <= 8 || hasBadChars) {
            invoke.reject("Разрешены только безопасные ссылки, начинающиеся с https://")
            return
        }
        try {
            val viewIntent = Intent(Intent.ACTION_VIEW, Uri.parse(trimmed)).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            activity.startActivity(viewIntent)
            val ret = JSObject().apply {
                put("opened", true)
            }
            invoke.resolve(ret)
        } catch (e: Exception) {
            invoke.reject("Не удалось открыть браузер: ${e.message}")
        }
    }

    private fun isNotificationsPermissionGranted(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(
                activity,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
        } else {
            true
        }
    }

    private fun maybeRequestNotificationsPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            !notificationsRequestedOnce &&
            !isNotificationsPermissionGranted()
        ) {
            notificationsRequestedOnce = true
            ActivityCompat.requestPermissions(
                activity,
                arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                7893
            )
        }
    }
}
