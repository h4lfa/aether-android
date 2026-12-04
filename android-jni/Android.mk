LOCAL_PATH := $(call my-dir)

include $(CLEAR_VARS)
LOCAL_MODULE := hev-socks5-tunnel-prebuilt
LOCAL_SRC_FILES := $(HEV_LIB_DIR)/libhev-socks5-tunnel.so
include $(PREBUILT_SHARED_LIBRARY)

include $(CLEAR_VARS)
LOCAL_MODULE := tproxy_jni
LOCAL_SRC_FILES := tproxy_jni.c
LOCAL_SHARED_LIBRARIES := hev-socks5-tunnel-prebuilt
LOCAL_LDLIBS := -llog
LOCAL_LDFLAGS := -Wl,-z,max-page-size=16384
include $(BUILD_SHARED_LIBRARY)
