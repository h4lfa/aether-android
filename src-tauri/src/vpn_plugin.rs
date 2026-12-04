#[cfg(target_os = "android")]
use crate::mihomo_api::{self, CoreLogEntry};
#[cfg(target_os = "android")]
use crate::supervisor::CoreSupervisor;
use serde::{Deserialize, Serialize};
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

#[cfg(target_os = "android")]
use std::sync::atomic::Ordering;
#[cfg(target_os = "android")]
use tauri::{
    ipc::{Channel, InvokeResponseBody},
    plugin::PluginHandle,
    AppHandle, Emitter,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnPermissionState {
    pub granted: bool,
    pub notifications_granted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeAreaInsets {
    #[serde(default)]
    pub top: i32,
    #[serde(default)]
    pub right: i32,
    #[serde(default)]
    pub bottom: i32,
    #[serde(default)]
    pub left: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartVpnRequest {
    pub config_path: String,
    pub data_dir: String,
    pub mixed_port: u16,
    pub ipv6: bool,
    pub disallowed_apps: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartVpnResult {
    #[serde(default)]
    pub started: bool,
    #[serde(default)]
    pub permission_denied: bool,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub mixed_port: u16,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopVpnResult {
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnStatusSnapshot {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub permission_granted: bool,
    #[serde(default)]
    pub mixed_port: u16,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledAppInfo {
    pub name: String,
    pub package_name: String,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnStateEvent {
    pub state: String,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub permission_granted: bool,
    #[serde(default)]
    pub mixed_port: u16,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnLogEvent {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkEvent {
    pub url: String,
}

#[cfg(target_os = "android")]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledAppsResponse {
    #[serde(default)]
    apps: Vec<InstalledAppInfo>,
}

#[cfg(target_os = "android")]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PendingDeepLinkResponse {
    url: Option<String>,
}

#[cfg(target_os = "android")]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenExternalUrlResponse {
    #[serde(default)]
    opened: bool,
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RegisterListenerRequest {
    event: &'static str,
    handler: Channel,
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenExternalUrlRequest {
    url: String,
}

pub struct AetherVpnBridge<R: Runtime> {
    #[cfg(target_os = "android")]
    handle: PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    _marker: std::marker::PhantomData<R>,
}

impl<R: Runtime> AetherVpnBridge<R> {
    pub async fn check_vpn_permission(&self) -> Result<VpnPermissionState, String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<VpnPermissionState>("checkVpnPermission", ())
                .await
                .map_err(|e| format!("Ошибка проверки разрешения VPN: {}", e))
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(VpnPermissionState {
                granted: false,
                notifications_granted: false,
            })
        }
    }

    pub async fn request_vpn_permission(&self) -> Result<VpnPermissionState, String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<VpnPermissionState>("requestVpnPermission", ())
                .await
                .map_err(|e| format!("Ошибка запроса разрешения VPN: {}", e))
        }
        #[cfg(not(target_os = "android"))]
        {
            Err("Системное разрешение Android VPN доступно только на Android".to_string())
        }
    }

    pub async fn start_vpn(&self, req: StartVpnRequest) -> Result<StartVpnResult, String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<StartVpnResult>("startVpn", req)
                .await
                .map_err(|e| format!("Ошибка запуска AetherVpnService: {}", e))
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = req;
            Err("Запуск AetherVpnService доступен только на Android".to_string())
        }
    }

    pub async fn stop_vpn(&self) -> Result<StopVpnResult, String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<StopVpnResult>("stopVpn", ())
                .await
                .map_err(|e| format!("Ошибка остановки AetherVpnService: {}", e))
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(StopVpnResult {
                stopped: true,
                state: "disconnected".to_string(),
            })
        }
    }

    pub async fn get_vpn_status(&self) -> Result<VpnStatusSnapshot, String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<VpnStatusSnapshot>("getVpnStatus", ())
                .await
                .map_err(|e| format!("Ошибка чтения статуса AetherVpnService: {}", e))
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(VpnStatusSnapshot {
                state: "disconnected".to_string(),
                running: false,
                permission_granted: false,
                mixed_port: 7892,
                last_error: None,
            })
        }
    }

    pub async fn get_installed_apps(&self) -> Result<Vec<InstalledAppInfo>, String> {
        #[cfg(target_os = "android")]
        {
            let res = self
                .handle
                .run_mobile_plugin_async::<InstalledAppsResponse>("getInstalledApps", ())
                .await
                .map_err(|e| format!("Ошибка получения списка приложений: {}", e))?;
            Ok(res.apps)
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(Vec::new())
        }
    }

    pub async fn open_external_url(&self, url: String) -> Result<bool, String> {
        #[cfg(target_os = "android")]
        {
            let res = self
                .handle
                .run_mobile_plugin_async::<OpenExternalUrlResponse>(
                    "openExternalUrl",
                    OpenExternalUrlRequest { url },
                )
                .await
                .map_err(|e| format!("Не удалось открыть ссылку в Android: {}", e))?;
            Ok(res.opened)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = url;
            Ok(false)
        }
    }

    pub async fn get_pending_deep_link(&self) -> Result<Option<String>, String> {
        #[cfg(target_os = "android")]
        {
            let res = self
                .handle
                .run_mobile_plugin_async::<PendingDeepLinkResponse>("getPendingDeepLink", ())
                .await
                .map_err(|e| format!("Ошибка чтения входящей ссылки: {}", e))?;
            Ok(res.url.filter(|s| !s.trim().is_empty()))
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(None)
        }
    }

    pub async fn get_safe_area_insets(&self) -> Result<SafeAreaInsets, String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<SafeAreaInsets>("getSafeAreaInsets", ())
                .await
                .map_err(|e| format!("Ошибка чтения отступов safe-area: {}", e))
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(SafeAreaInsets {
                top: 0,
                right: 0,
                bottom: 0,
                left: 0,
            })
        }
    }
}

#[cfg(target_os = "android")]
fn subscribe_android_events<R: Runtime>(
    app: &AppHandle<R>,
    handle: &PluginHandle<R>,
) -> Result<(), Box<dyn std::error::Error>> {
    // 1. vpn-state-changed -> CoreSupervisor + Tauri frontend event
    let app_state = app.clone();
    handle.run_mobile_plugin::<()>(
        "registerListener",
        RegisterListenerRequest {
            event: "vpn-state-changed",
            handler: Channel::new(move |msg| {
                if let InvokeResponseBody::Json(raw) = msg {
                    if let Ok(ev) = serde_json::from_str::<VpnStateEvent>(&raw) {
                        sync_state_event(&app_state, &ev);
                        let _ = app_state.emit("vpn-state-changed", &ev);
                    }
                }
                Ok(())
            }),
        },
    )?;

    // 2. vpn-log -> CoreSupervisor log buffer + "vpn-log" / "core-log" events
    let app_log = app.clone();
    handle.run_mobile_plugin::<()>(
        "registerListener",
        RegisterListenerRequest {
            event: "vpn-log",
            handler: Channel::new(move |msg| {
                if let InvokeResponseBody::Json(raw) = msg {
                    if let Ok(ev) = serde_json::from_str::<VpnLogEvent>(&raw) {
                        let _ = app_log.emit("vpn-log", &ev);
                        if let Some(supervisor) = app_log.try_state::<CoreSupervisor>() {
                            let is_dup_mihomo_line = supervisor.is_connected.load(Ordering::Relaxed)
                                && ev.message.starts_with("time=")
                                && ev.message.contains("msg=");
                            if !is_dup_mihomo_line {
                                supervisor.push_log(
                                    &app_log,
                                    CoreLogEntry {
                                        timestamp: mihomo_api::current_hms(),
                                        level: ev.level,
                                        message: ev.message,
                                    },
                                );
                            }
                        }
                    }
                }
                Ok(())
            }),
        },
    )?;

    // 3. deep-link-url -> buffer + "deep-link-url" and "deep-link-received" events
    let app_dl = app.clone();
    handle.run_mobile_plugin::<()>(
        "registerListener",
        RegisterListenerRequest {
            event: "deep-link-url",
            handler: Channel::new(move |msg| {
                if let InvokeResponseBody::Json(raw) = msg {
                    if let Ok(ev) = serde_json::from_str::<DeepLinkEvent>(&raw) {
                        let clean = ev.url.trim().to_string();
                        if !clean.is_empty() {
                            if let Some(supervisor) = app_dl.try_state::<CoreSupervisor>() {
                                supervisor.set_pending_deep_link(Some(clean.clone()));
                            }
                            let _ =
                                app_dl.emit("deep-link-url", &DeepLinkEvent { url: clean.clone() });
                            let _ = app_dl.emit("deep-link-received", clean);
                        }
                    }
                }
                Ok(())
            }),
        },
    )?;

    Ok(())
}

#[cfg(target_os = "android")]
fn sync_state_event<R: Runtime>(app: &AppHandle<R>, ev: &VpnStateEvent) {
    let Some(supervisor) = app.try_state::<CoreSupervisor>() else {
        return;
    };

    supervisor
        .vpn_permission_granted
        .store(ev.permission_granted, Ordering::SeqCst);

    if ev.mixed_port > 0 {
        if let Ok(mut mp) = supervisor.active_mixed_port.lock() {
            *mp = ev.mixed_port;
        }
    }

    supervisor.is_connected.store(ev.running, Ordering::SeqCst);

    if let Ok(mut sg) = supervisor.connection_state.lock() {
        *sg = ev.state.clone();
    }
    if let Ok(mut eg) = supervisor.last_error.lock() {
        *eg = ev.last_error.clone();
    }

    if ev.running {
        supervisor.start_streams_and_watchdog(app);
    } else if ev.state == "disconnected" || ev.state == "error" {
        supervisor.stop_streams_only();
        if let Ok(mut md5_guard) = supervisor.last_applied_md5.lock() {
            *md5_guard = None;
        }
        if let Ok(mut tun_guard) = supervisor.last_tun_signature.lock() {
            *tun_guard = None;
        }
    }

    supervisor.emit_status(app);
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::<R>::new("aether-vpn")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            {
                let handle = api.register_android_plugin("app.aether.android", "AetherVpnPlugin")?;
                if let Err(err) = subscribe_android_events(app, &handle) {
                    if let Some(supervisor) = app.try_state::<CoreSupervisor>() {
                        supervisor.push_log(
                            app,
                            CoreLogEntry {
                                timestamp: mihomo_api::current_hms(),
                                level: "warning".to_string(),
                                message: format!(
                                    "Не удалось подписаться на события AetherVpnPlugin: {}",
                                    err
                                ),
                            },
                        );
                    }
                }
                app.manage(AetherVpnBridge { handle });
            }

            #[cfg(not(target_os = "android"))]
            {
                let _ = api;
                app.manage(AetherVpnBridge::<R> {
                    _marker: std::marker::PhantomData,
                });
            }

            Ok(())
        })
        .build()
}
