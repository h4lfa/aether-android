package app.aether.android

object TProxyService {
    init {
        System.loadLibrary("hev-socks5-tunnel")
        try {
            System.loadLibrary("tproxy_jni")
        } catch (_: UnsatisfiedLinkError) {
            // Fallback if JNI symbols were compiled directly into libhev-socks5-tunnel.so
        }
    }

    @JvmStatic
    external fun TProxyStartService(configPath: String, fd: Int): Int

    @JvmStatic
    external fun TProxyStopService()
}
