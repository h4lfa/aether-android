package app.aether.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

class AetherVpnService : VpnService() {

    companion object {
        const val ACTION_START = "app.aether.android.ACTION_START_VPN"
        const val ACTION_STOP = "app.aether.android.ACTION_STOP_VPN"

        const val EXTRA_CONFIG_PATH = "config_path"
        const val EXTRA_DATA_DIR = "data_dir"
        const val EXTRA_MIXED_PORT = "mixed_port"
        const val EXTRA_IPV6 = "ipv6"
        const val EXTRA_DISALLOWED_APPS = "disallowed_apps"

        private const val CHANNEL_ID = "aether_vpn_channel"
        private const val NOTIFICATION_ID = 7892
        private const val PREFS_NAME = "aether_vpn_prefs"
        private const val KEY_CONFIG_PATH = "config_path"
        private const val KEY_DATA_DIR = "data_dir"
        private const val KEY_MIXED_PORT = "mixed_port"
        private const val KEY_IPV6 = "ipv6"
        private const val KEY_DISALLOWED_APPS = "disallowed_apps"

        @Volatile
        var connectionState: String = "disconnected"
            private set

        @Volatile
        var activeMixedPort: Int = 7892
            private set

        @Volatile
        var lastError: String? = null
            private set

        @Volatile
        private var stateListener: ((String, Int, String?) -> Unit)? = null

        @Volatile
        private var logListener: ((String, String) -> Unit)? = null

        private val recentLogs = ArrayDeque<Pair<String, String>>(150)

        fun setStateListener(listener: ((String, Int, String?) -> Unit)?) {
            stateListener = listener
        }

        fun setLogListener(listener: ((String, String) -> Unit)?) {
            logListener = listener
        }

        fun getRecentLogs(): List<Pair<String, String>> = synchronized(recentLogs) {
            recentLogs.toList()
        }

        private fun pushLog(level: String, message: String) {
            synchronized(recentLogs) {
                if (recentLogs.size >= 150) {
                    recentLogs.removeFirst()
                }
                recentLogs.addLast(level to message)
            }
            logListener?.invoke(level, message)
        }

        fun saveRuntimeParams(
            context: Context,
            configPath: String,
            dataDir: String,
            mixedPort: Int,
            ipv6: Boolean,
            disallowedApps: List<String>
        ) {
            context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_CONFIG_PATH, configPath)
                .putString(KEY_DATA_DIR, dataDir)
                .putInt(KEY_MIXED_PORT, mixedPort)
                .putBoolean(KEY_IPV6, ipv6)
                .putStringSet(KEY_DISALLOWED_APPS, disallowedApps.toSet())
                .apply()
        }

        fun start(
            context: Context,
            configPath: String,
            dataDir: String,
            mixedPort: Int,
            ipv6: Boolean,
            disallowedApps: List<String>
        ) {
            saveRuntimeParams(context, configPath, dataDir, mixedPort, ipv6, disallowedApps)
            val intent = Intent(context, AetherVpnService::class.java).apply {
                action = ACTION_START
                putExtra(EXTRA_CONFIG_PATH, configPath)
                putExtra(EXTRA_DATA_DIR, dataDir)
                putExtra(EXTRA_MIXED_PORT, mixedPort)
                putExtra(EXTRA_IPV6, ipv6)
                putStringArrayListExtra(EXTRA_DISALLOWED_APPS, ArrayList(disallowedApps))
            }
            ContextCompat.startForegroundService(context, intent)
        }

        fun startFromSavedPrefs(context: Context): Boolean {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val defaultDir = context.filesDir.absolutePath
            val defaultConfig = File(context.filesDir, "config.yaml").absolutePath
            val configPath = prefs.getString(KEY_CONFIG_PATH, defaultConfig) ?: defaultConfig
            if (!File(configPath).exists()) {
                return false
            }
            val dataDir = prefs.getString(KEY_DATA_DIR, defaultDir) ?: defaultDir
            val mixedPort = prefs.getInt(KEY_MIXED_PORT, 7892)
            val ipv6 = prefs.getBoolean(KEY_IPV6, false)
            val disallowed = prefs.getStringSet(KEY_DISALLOWED_APPS, emptySet())?.toList() ?: emptyList()
            start(context, configPath, dataDir, mixedPort, ipv6, disallowed)
            return true
        }

        fun requestStop(context: Context) {
            val intent = Intent(context, AetherVpnService::class.java).apply {
                action = ACTION_STOP
            }
            try {
                context.startService(intent)
            } catch (_: Exception) {
                // Service may not be running
            }
        }
    }

    private val vpnExecutor = Executors.newSingleThreadExecutor()
    private val sessionGeneration = AtomicLong(0)

    @Volatile
    private var stopping = false

    private var tunInterface: ParcelFileDescriptor? = null
    private var tunnelThread: Thread? = null
    private var mihomoProcess: Process? = null
    private var mihomoLogThread: Thread? = null

    override fun onCreate() {
        super.onCreate()
        ensureNotificationChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            vpnExecutor.execute {
                stopVpnInternal(emitDisconnected = true)
            }
            return START_NOT_STICKY
        }

        startForegroundCompat(buildNotification("Подключение VPN..."))

        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val defaultDir = filesDir.absolutePath
        val defaultConfig = File(filesDir, "config.yaml").absolutePath

        val configPath = intent?.getStringExtra(EXTRA_CONFIG_PATH)
            ?: prefs.getString(KEY_CONFIG_PATH, defaultConfig)
            ?: defaultConfig
        val dataDir = intent?.getStringExtra(EXTRA_DATA_DIR)
            ?: prefs.getString(KEY_DATA_DIR, defaultDir)
            ?: defaultDir
        val mixedPort = intent?.getIntExtra(EXTRA_MIXED_PORT, 7892)
            ?: prefs.getInt(KEY_MIXED_PORT, 7892)
        val ipv6 = intent?.getBooleanExtra(EXTRA_IPV6, false)
            ?: prefs.getBoolean(KEY_IPV6, false)
        val disallowedApps = intent?.getStringArrayListExtra(EXTRA_DISALLOWED_APPS)
            ?: prefs.getStringSet(KEY_DISALLOWED_APPS, emptySet())?.toList()
            ?: emptyList()

        saveRuntimeParams(this, configPath, dataDir, mixedPort, ipv6, disallowedApps)

        vpnExecutor.execute {
            startVpnSequence(configPath, dataDir, mixedPort, ipv6, disallowedApps)
        }
        return START_NOT_STICKY
    }

    override fun onRevoke() {
        super.onRevoke()
        pushLog("warning", "Разрешение Android VPN было отозвано системой")
        vpnExecutor.execute {
            stopVpnInternal(emitDisconnected = true)
        }
    }

    override fun onDestroy() {
        teardownTunnelAndProcess()
        if (connectionState == "connected" || connectionState == "connecting") {
            updateState("disconnected", activeMixedPort, lastError)
        }
        vpnExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun startVpnSequence(
        configPath: String,
        dataDir: String,
        mixedPort: Int,
        ipv6: Boolean,
        disallowedApps: List<String>
    ) {
        teardownTunnelAndProcess()
        stopping = false
        updateState("connecting", mixedPort, null)

        val configFile = File(configPath)
        if (!configFile.exists()) {
            failStart("Не найден файл конфигурации mihomo: $configPath")
            return
        }

        val mihomoBin = File(applicationInfo.nativeLibraryDir, "libmihomo.so")
        if (!mihomoBin.exists()) {
            failStart("Не найден бинарник ядра libmihomo.so в ${applicationInfo.nativeLibraryDir}")
            return
        }

        val dataDirFile = File(dataDir).apply { mkdirs() }
        val startupLines = ArrayList<String>(30)

        val proc = try {
            ProcessBuilder(
                mihomoBin.absolutePath,
                "-d",
                dataDirFile.absolutePath,
                "-f",
                configFile.absolutePath
            )
                .directory(dataDirFile)
                .redirectErrorStream(true)
                .start()
        } catch (e: Exception) {
            failStart("Не удалось запустить процесс libmihomo.so: ${e.message}")
            return
        }

        mihomoProcess = proc
        mihomoLogThread = Thread({
            try {
                BufferedReader(InputStreamReader(proc.inputStream)).use { reader ->
                    var line: String?
                    while (reader.readLine().also { line = it } != null) {
                        val text = line?.trim().orEmpty()
                        if (text.isNotEmpty()) {
                            synchronized(startupLines) {
                                if (startupLines.size < 30) {
                                    startupLines.add(text)
                                }
                            }
                            val lvl = when {
                                text.contains("level=error", ignoreCase = true) ||
                                    text.contains("fatal", ignoreCase = true) -> "error"
                                text.contains("level=warning", ignoreCase = true) -> "warning"
                                else -> "info"
                            }
                            pushLog(lvl, text)
                        }
                    }
                }
            } catch (_: Exception) {
                // Process stream closed on shutdown
            }
        }, "AetherMihomoLogs").apply {
            isDaemon = true
            start()
        }

        val deadline = System.currentTimeMillis() + 4500L
        var portReady = false
        while (System.currentTimeMillis() < deadline) {
            if (!proc.isAlive) {
                break
            }
            if (isTcpPortReady("127.0.0.1", mixedPort)) {
                portReady = true
                break
            }
            try {
                Thread.sleep(100)
            } catch (_: InterruptedException) {
                break
            }
        }

        if (!proc.isAlive || !portReady) {
            val details = synchronized(startupLines) {
                startupLines.takeLast(8).joinToString("\n")
            }
            val msg = if (details.isNotBlank()) {
                "Ядро libmihomo.so завершилось или не открыло порт $mixedPort:\n$details"
            } else {
                "Ядро libmihomo.so не открыло локальный порт 127.0.0.1:$mixedPort"
            }
            failStart(msg)
            return
        }

        val builder = Builder()
            .setSession("Aether VPN")
            .setMtu(1280)
            .addAddress("10.10.0.1", 30)
            .addRoute("0.0.0.0", 0)
            .addDnsServer("198.18.0.2")

        if (ipv6) {
            builder.addAddress("fd00:10:10::1", 126)
            builder.addRoute("::", 0)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            builder.setMetered(false)
        }

        // Prevent routing loop back into Aether itself
        try {
            builder.addDisallowedApplication(packageName)
        } catch (_: Exception) {
        }

        for (pkg in disallowedApps) {
            val clean = pkg.trim()
            if (clean.isNotEmpty() && clean != packageName) {
                try {
                    builder.addDisallowedApplication(clean)
                } catch (_: PackageManager.NameNotFoundException) {
                    // Package may have been uninstalled
                }
            }
        }

        val pfd = try {
            builder.establish()
        } catch (e: Exception) {
            failStart("Ошибка создания системного TUN-интерфейса: ${e.message}")
            return
        }

        if (pfd == null) {
            failStart("VpnService.Builder.establish() вернул null (нет разрешения VPN)")
            return
        }

        tunInterface = pfd
        val hevConfigFile = writeHevSocks5TunnelConfig(filesDir, mixedPort, ipv6)
        val generation = sessionGeneration.incrementAndGet()
        val tunFd = pfd.fd

        tunnelThread = Thread({
            val rc = try {
                TProxyService.TProxyStartService(hevConfigFile.absolutePath, tunFd)
            } catch (t: Throwable) {
                pushLog("error", "Сбой JNI hev-socks5-tunnel: ${t.message}")
                -1
            }
            if (!stopping && sessionGeneration.get() == generation) {
                pushLog("error", "Мост hev-socks5-tunnel завершился неожиданно (код $rc)")
                vpnExecutor.execute {
                    if (!stopping && sessionGeneration.get() == generation) {
                        lastError = "Туннель hev-socks5-tunnel завершился с кодом $rc"
                        teardownTunnelAndProcess()
                        updateState("error", mixedPort, lastError)
                        stopForegroundServiceCleanly()
                    }
                }
            }
        }, "AetherHevTunnel").apply {
            isDaemon = true
            start()
        }

        try {
            Thread.sleep(150)
        } catch (_: InterruptedException) {
        }

        if (tunnelThread?.isAlive != true || mihomoProcess?.isAlive != true) {
            if (connectionState != "error") {
                failStart("Не удалось запустить связку libmihomo.so + hev-socks5-tunnel")
            }
            return
        }

        updateNotification("Подключено • 127.0.0.1:$mixedPort (MTU 1280)")
        updateState("connected", mixedPort, null)
        pushLog("info", "Android VPN запущен (TUN 10.10.0.1/30, DNS 198.18.0.2, SOCKS5 127.0.0.1:$mixedPort)")
    }

    private fun writeHevSocks5TunnelConfig(dir: File, mixedPort: Int, ipv6: Boolean): File {
        val ipv6Line = if (ipv6) "\n  ipv6: 'fd00:10:10::1'" else ""
        val yaml = """
tunnel:
  mtu: 1280
  ipv4: 10.10.0.1$ipv6Line
socks5:
  port: $mixedPort
  address: 127.0.0.1
  udp: 'udp'
mapdns:
  address: 198.18.0.2
  port: 53
  network: 198.18.0.0
  netmask: 255.254.0.0
  cache-size: 10000
misc:
  task-stack-size: 81920
  connect-timeout: 10000
  tcp-read-write-timeout: 300000
  udp-read-write-timeout: 60000
  log-level: warn
""".trimIndent() + "\n"
        val outFile = File(dir, "hev-socks5-tunnel.yaml")
        outFile.writeText(yaml, Charsets.UTF_8)
        return outFile
    }

    private fun failStart(message: String) {
        pushLog("error", message)
        teardownTunnelAndProcess()
        updateState("error", activeMixedPort, message)
        stopForegroundServiceCleanly()
    }

    private fun stopVpnInternal(emitDisconnected: Boolean) {
        teardownTunnelAndProcess()
        if (emitDisconnected) {
            updateState("disconnected", activeMixedPort, null)
        }
        stopForegroundServiceCleanly()
    }

    private fun teardownTunnelAndProcess() {
        stopping = true
        sessionGeneration.incrementAndGet()

        val tThread = tunnelThread
        tunnelThread = null
        if (tThread != null) {
            try {
                TProxyService.TProxyStopService()
            } catch (_: Throwable) {
            }
            try {
                tThread.join(2500)
            } catch (_: InterruptedException) {
            }
        }

        val pfd = tunInterface
        tunInterface = null
        if (pfd != null) {
            try {
                pfd.close()
            } catch (_: Exception) {
            }
        }

        val proc = mihomoProcess
        mihomoProcess = null
        if (proc != null) {
            try {
                proc.destroy()
                if (!proc.waitFor(800, TimeUnit.MILLISECONDS)) {
                    proc.destroyForcibly()
                    proc.waitFor(500, TimeUnit.MILLISECONDS)
                }
            } catch (_: Exception) {
                try {
                    proc.destroyForcibly()
                } catch (_: Exception) {
                }
            }
        }

        mihomoLogThread = null
    }

    private fun isTcpPortReady(host: String, port: Int): Boolean {
        return try {
            Socket().use { sock ->
                sock.connect(InetSocketAddress(host, port), 150)
                true
            }
        } catch (_: Exception) {
            false
        }
    }

    private fun updateState(state: String, mixedPort: Int, error: String?) {
        connectionState = state
        activeMixedPort = mixedPort
        lastError = error
        stateListener?.invoke(state, mixedPort, error)
        AetherTileService.requestRefresh(this)
    }

    private fun ensureNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = getSystemService(NotificationManager::class.java) ?: return
            val existing = mgr.getNotificationChannel(CHANNEL_ID)
            if (existing == null) {
                val channel = NotificationChannel(
                    CHANNEL_ID,
                    "Aether VPN",
                    NotificationManager.IMPORTANCE_LOW
                ).apply {
                    description = "Статус активного VPN-подключения Aether"
                    setShowBadge(false)
                }
                mgr.createNotificationChannel(channel)
            }
        }
    }

    private fun buildNotification(statusText: String): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPending = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val stopIntent = Intent(this, AetherVpnService::class.java).apply {
            action = ACTION_STOP
        }
        val stopPending = PendingIntent.getService(
            this,
            1,
            stopIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_vpn_tile)
            .setContentTitle("Aether VPN")
            .setContentText(statusText)
            .setContentIntent(openPending)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .addAction(0, "Отключить", stopPending)
            .build()
    }

    private fun updateNotification(statusText: String) {
        val mgr = getSystemService(NotificationManager::class.java) ?: return
        mgr.notify(NOTIFICATION_ID, buildNotification(statusText))
    }

    private fun startForegroundCompat(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun stopForegroundServiceCleanly() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            stopForeground(STOP_FOREGROUND_REMOVE)
        } else {
            @Suppress("DEPRECATION")
            stopForeground(true)
        }
        stopSelf()
    }
}
