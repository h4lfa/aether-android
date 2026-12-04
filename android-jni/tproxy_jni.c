#include <jni.h>
#include <stddef.h>

extern int hev_socks5_tunnel_main_from_file(const char *config_path, int tun_fd);
extern void hev_socks5_tunnel_quit(void);

JNIEXPORT jint JNICALL
Java_app_aether_android_TProxyService_TProxyStartService(
    JNIEnv *env,
    jclass clazz,
    jstring config_path,
    jint tun_fd
) {
    (void)clazz;
    if (config_path == NULL || tun_fd < 0) {
        return -1;
    }

    const char *path = (*env)->GetStringUTFChars(env, config_path, NULL);
    if (path == NULL) {
        return -1;
    }

    int res = hev_socks5_tunnel_main_from_file(path, (int)tun_fd);
    (*env)->ReleaseStringUTFChars(env, config_path, path);
    return (jint)res;
}

JNIEXPORT void JNICALL
Java_app_aether_android_TProxyService_TProxyStopService(
    JNIEnv *env,
    jclass clazz
) {
    (void)env;
    (void)clazz;
    hev_socks5_tunnel_quit();
}
