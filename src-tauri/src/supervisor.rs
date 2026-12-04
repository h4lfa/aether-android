use crate::config_gen::{self, CoreConfigOptions, DEFAULT_CONTROLLER_PORT, DEFAULT_MIXED_PORT};
use crate::mihomo_api::{self, CoreLogEntry};
#[cfg(target_os = "android")]
use crate::vpn_plugin::StartVpnRequest;
use crate::vpn_plugin::{AetherVpnBridge, VpnStateEvent};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, Runtime};

const LOG_RING_CAPACITY: usize = 500;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreStatusPayload {
    pub connection_state: String,
    pub routing_mode: String,
    pub proxy_mode: String,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub vpn_permission_granted: bool,
    pub last_error: Option<String>,
}

pub struct CoreSupervisor {
    pub last_applied_md5: Mutex<Option<String>>,
    pub last_tun_signature: Mutex<Option<(bool, Vec<String>)>>,
    pub session_secret: Mutex<String>,
    pub active_mixed_port: Mutex<u16>,
    pub active_controller_port: Mutex<u16>,
    pub config_options: Mutex<CoreConfigOptions>,
    pub connection_state: Mutex<String>,
    pub last_error: Mutex<Option<String>>,
    pub pending_deep_link: Mutex<Option<String>>,
    pub logs: Arc<Mutex<VecDeque<CoreLogEntry>>>,
    pub is_connected: Arc<AtomicBool>,
    pub streams_active: Arc<AtomicBool>,
    pub app_visible: Arc<AtomicBool>,
    pub vpn_permission_granted: Arc<AtomicBool>,
    pub watchdog_generation: Arc<AtomicU64>,
}

impl Default for CoreSupervisor {
    fn default() -> Self {
        Self {
            last_applied_md5: Mutex::new(None),
            last_tun_signature: Mutex::new(None),
            session_secret: Mutex::new(uuid::Uuid::new_v4().simple().to_string()),
            active_mixed_port: Mutex::new(DEFAULT_MIXED_PORT),
            active_controller_port: Mutex::new(DEFAULT_CONTROLLER_PORT),
            config_options: Mutex::new(CoreConfigOptions::default()),
            connection_state: Mutex::new("disconnected".to_string()),
            last_error: Mutex::new(None),
            pending_deep_link: Mutex::new(None),
            logs: Arc::new(Mutex::new(VecDeque::with_capacity(LOG_RING_CAPACITY))),
            is_connected: Arc::new(AtomicBool::new(false)),
            streams_active: Arc::new(AtomicBool::new(false)),
            app_visible: Arc::new(AtomicBool::new(true)),
            vpn_permission_granted: Arc::new(AtomicBool::new(false)),
            watchdog_generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl CoreSupervisor {
    pub fn push_log<R: Runtime>(&self, app: &AppHandle<R>, entry: CoreLogEntry) {
        if let Ok(mut buf) = self.logs.lock() {
            if buf.len() >= LOG_RING_CAPACITY {
                buf.pop_front();
            }
            buf.push_back(entry.clone());
        }
        let _ = app.emit("core-log", entry);
    }

    pub fn set_pending_deep_link(&self, url: Option<String>) {
        if let Ok(mut guard) = self.pending_deep_link.lock() {
            *guard = url.filter(|s| !s.trim().is_empty());
        }
    }

    pub fn take_pending_deep_link(&self) -> Option<String> {
        self.pending_deep_link
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }

    pub fn snapshot_status(&self) -> CoreStatusPayload {
        let opts = self
            .config_options
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        CoreStatusPayload {
            connection_state: self
                .connection_state
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| "disconnected".to_string()),
            routing_mode: opts.routing_mode,
            proxy_mode: opts.proxy_mode,
            mixed_port: *self
                .active_mixed_port
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
            controller_port: *self
                .active_controller_port
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
            vpn_permission_granted: self.vpn_permission_granted.load(Ordering::Relaxed),
            last_error: self.last_error.lock().ok().and_then(|g| g.clone()),
        }
    }

    pub fn emit_status<R: Runtime>(&self, app: &AppHandle<R>) {
        let _ = app.emit("core-status-changed", self.snapshot_status());
    }

    pub fn ensure_persistent_secret<R: Runtime>(&self, app: &AppHandle<R>) -> Result<String, String> {
        let app_data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Не удалось получить каталог данных приложения: {}", e))?;
        let secret = config_gen::load_or_create_controller_secret(&app_data_dir);
        if let Ok(mut guard) = self.session_secret.lock() {
            *guard = secret.clone();
        }
        Ok(secret)
    }

    pub fn stop_streams_only(&self) {
        self.streams_active.store(false, Ordering::SeqCst);
        self.watchdog_generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn start_streams_and_watchdog<R: Runtime>(&self, app: &AppHandle<R>) {
        if self
            .streams_active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let generation = self.watchdog_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let controller_port = *self
            .active_controller_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let secret = self
            .session_secret
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        let app_for_log = app.clone();
        let push_log: Arc<dyn Fn(CoreLogEntry) + Send + Sync> = Arc::new(move |entry| {
            let sup = app_for_log.state::<CoreSupervisor>();
            sup.push_log(&app_for_log, entry);
        });

        mihomo_api::spawn_ws_streams(
            app.clone(),
            controller_port,
            secret.clone(),
            generation,
            self.watchdog_generation.clone(),
            self.is_connected.clone(),
            self.app_visible.clone(),
            push_log,
        );

        self.spawn_watchdog(app.clone(), controller_port, secret, generation);
    }

    pub async fn sync_from_native_status<R: Runtime>(&self, app: &AppHandle<R>) {
        let Some(bridge) = app.try_state::<AetherVpnBridge<R>>() else {
            return;
        };

        if let Ok(perm) = bridge.check_vpn_permission().await {
            self.vpn_permission_granted
                .store(perm.granted, Ordering::SeqCst);
        }

        if let Ok(status) = bridge.get_vpn_status().await {
            self.vpn_permission_granted
                .store(status.permission_granted, Ordering::SeqCst);
            if status.mixed_port > 0 {
                if let Ok(mut mp) = self.active_mixed_port.lock() {
                    *mp = status.mixed_port;
                }
            }
            self.is_connected.store(status.running, Ordering::SeqCst);
            if let Ok(mut sg) = self.connection_state.lock() {
                if !status.state.is_empty() {
                    *sg = status.state;
                }
            }
            if let Ok(mut eg) = self.last_error.lock() {
                *eg = status.last_error;
            }
            if status.running {
                let _ = self.ensure_persistent_secret(app);
                self.start_streams_and_watchdog(app);
            } else {
                self.stop_streams_only();
            }
        }
    }

    /// Generates `config.yaml` in `app_data_dir` and manages `libmihomo.so` + `hev-socks5-tunnel` via `AetherVpnPlugin`.
    pub async fn start_or_apply<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<CoreStatusPayload, String> {
        let opts = self
            .config_options
            .lock()
            .map_err(|_| "Ошибка блокировки конфигурации".to_string())?
            .clone();

        let app_data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Не удалось получить каталог данных приложения: {}", e))?;

        let _ = config_gen::save_core_options(&app_data_dir, &opts);
        let secret = self.ensure_persistent_secret(app)?;

        // Check Android VPN consent before launching native service; notification denial on Android 13+ never blocks VPN.
        #[cfg(target_os = "android")]
        if let Some(bridge) = app.try_state::<AetherVpnBridge<R>>() {
            let mut perm = bridge.check_vpn_permission().await?;
            if !perm.granted {
                perm = bridge.request_vpn_permission().await?;
            }
            self.vpn_permission_granted
                .store(perm.granted, Ordering::SeqCst);
            if !perm.granted {
                let msg = "Пользователь не выдал системное разрешение Android VPN".to_string();
                if let Ok(mut sg) = self.connection_state.lock() {
                    *sg = "disconnected".to_string();
                }
                if let Ok(mut eg) = self.last_error.lock() {
                    *eg = Some(msg.clone());
                }
                self.push_log(
                    app,
                    CoreLogEntry {
                        timestamp: mihomo_api::current_hms(),
                        level: "warning".to_string(),
                        message: msg.clone(),
                    },
                );
                self.emit_status(app);
                return Err(msg);
            }
        }

        let current_mixed = *self
            .active_mixed_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let current_ctrl = *self
            .active_controller_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let already_running = self.is_connected.load(Ordering::Relaxed);

        let generated = config_gen::build_and_write_config(
            &app_data_dir,
            &opts,
            &secret,
            Some(if already_running {
                current_mixed
            } else {
                DEFAULT_MIXED_PORT
            }),
            Some(if already_running {
                current_ctrl
            } else {
                DEFAULT_CONTROLLER_PORT
            }),
            already_running,
        )?;

        let tun_signature = (opts.ipv6, opts.disallowed_apps.clone());
        let prev_md5 = self.last_applied_md5.lock().ok().and_then(|g| g.clone());
        let prev_tun = self.last_tun_signature.lock().ok().and_then(|g| g.clone());
        let tun_unchanged = prev_tun.as_ref() == Some(&tun_signature);

        if already_running && tun_unchanged && prev_md5.as_deref() == Some(generated.md5_hex.as_str()) {
            return Ok(self.snapshot_status());
        }

        if already_running
            && tun_unchanged
            && generated.mixed_port == current_mixed
            && generated.controller_port == current_ctrl
        {
            if let Ok(()) = mihomo_api::reload_configs_force(
                current_ctrl,
                &secret,
                &generated.config_path.to_string_lossy(),
            )
            .await
            {
                if let Ok(mut md5_guard) = self.last_applied_md5.lock() {
                    *md5_guard = Some(generated.md5_hex);
                }
                self.emit_status(app);
                return Ok(self.snapshot_status());
            }
        }

        if let Ok(mut mp) = self.active_mixed_port.lock() {
            *mp = generated.mixed_port;
        }
        if let Ok(mut cp) = self.active_controller_port.lock() {
            *cp = generated.controller_port;
        }

        #[cfg(not(target_os = "android"))]
        {
            let _ = (tun_signature, current_mixed, current_ctrl);
            let msg = format!(
                "Конфигурация {} подготовлена (mixed-port: {}, controller: {}). Запуск Android VPN доступен на устройстве Android.",
                generated.config_path.display(),
                generated.mixed_port,
                generated.controller_port
            );
            self.push_log(
                app,
                CoreLogEntry {
                    timestamp: mihomo_api::current_hms(),
                    level: "info".to_string(),
                    message: msg.clone(),
                },
            );
            return Err(msg);
        }

        #[cfg(target_os = "android")]
        {
            self.stop_streams_only();
            if let Ok(mut sg) = self.connection_state.lock() {
                *sg = "connecting".to_string();
            }
            if let Ok(mut eg) = self.last_error.lock() {
                *eg = None;
            }
            self.emit_status(app);

            let bridge = app
                .try_state::<AetherVpnBridge<R>>()
                .ok_or_else(|| "Плагин AetherVpnPlugin не инициализирован".to_string())?;

            let req = StartVpnRequest {
                config_path: generated.config_path.to_string_lossy().to_string(),
                data_dir: app_data_dir.to_string_lossy().to_string(),
                mixed_port: generated.mixed_port,
                ipv6: opts.ipv6,
                disallowed_apps: opts.disallowed_apps,
            };

            let res = bridge.start_vpn(req).await?;
            if res.permission_denied {
                self.vpn_permission_granted.store(false, Ordering::SeqCst);
                self.is_connected.store(false, Ordering::SeqCst);
                if let Ok(mut sg) = self.connection_state.lock() {
                    *sg = "disconnected".to_string();
                }
                let err_msg = res
                    .error
                    .unwrap_or_else(|| "Пользователь отклонил разрешение Android VPN".to_string());
                if let Ok(mut eg) = self.last_error.lock() {
                    *eg = Some(err_msg.clone());
                }
                self.emit_status(app);
                return Err(err_msg);
            }

            if !res.started {
                self.is_connected.store(false, Ordering::SeqCst);
                let err_msg = res
                    .error
                    .unwrap_or_else(|| "Не удалось запустить Android VPN-сервис".to_string());
                if let Ok(mut sg) = self.connection_state.lock() {
                    *sg = "error".to_string();
                }
                if let Ok(mut eg) = self.last_error.lock() {
                    *eg = Some(err_msg.clone());
                }
                let _ = app.emit(
                    "vpn-state-changed",
                    VpnStateEvent {
                        state: "error".to_string(),
                        running: false,
                        permission_granted: self.vpn_permission_granted.load(Ordering::Relaxed),
                        mixed_port: generated.mixed_port,
                        last_error: Some(err_msg.clone()),
                    },
                );
                self.emit_status(app);
                return Err(err_msg);
            }

            // Confirm local mihomo REST controller on 127.0.0.1 is responsive before attaching streams.
            for _ in 0..10 {
                if mihomo_api::check_version(generated.controller_port, &secret)
                    .await
                    .is_ok()
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(120)).await;
            }

            self.vpn_permission_granted.store(true, Ordering::SeqCst);
            self.is_connected.store(true, Ordering::SeqCst);
            if let Ok(mut sg) = self.connection_state.lock() {
                *sg = "connected".to_string();
            }
            if let Ok(mut eg) = self.last_error.lock() {
                *eg = None;
            }
            if let Ok(mut md5_guard) = self.last_applied_md5.lock() {
                *md5_guard = Some(generated.md5_hex);
            }
            if let Ok(mut tun_guard) = self.last_tun_signature.lock() {
                *tun_guard = Some(tun_signature);
            }

            self.start_streams_and_watchdog(app);
            self.emit_status(app);
            Ok(self.snapshot_status())
        }
    }

    fn spawn_watchdog<R: Runtime>(
        &self,
        app: AppHandle<R>,
        controller_port: u16,
        secret: String,
        generation: u64,
    ) {
        let gen_ref = self.watchdog_generation.clone();
        let connected_ref = self.is_connected.clone();
        let streams_ref = self.streams_active.clone();

        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;

                if !connected_ref.load(Ordering::Relaxed)
                    || gen_ref.load(Ordering::Relaxed) != generation
                {
                    break;
                }

                if mihomo_api::check_version(controller_port, &secret)
                    .await
                    .is_err()
                {
                    // Retry once after a short delay to avoid transient hiccups during route switch.
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    if !connected_ref.load(Ordering::Relaxed)
                        || gen_ref.load(Ordering::Relaxed) != generation
                    {
                        break;
                    }
                    if mihomo_api::check_version(controller_port, &secret)
                        .await
                        .is_ok()
                    {
                        continue;
                    }

                    let supervisor = app.state::<CoreSupervisor>();
                    connected_ref.store(false, Ordering::SeqCst);
                    streams_ref.store(false, Ordering::SeqCst);
                    let msg = "Watchdog: контроллер libmihomo.so перестал отвечать.";
                    if let Ok(mut sg) = supervisor.connection_state.lock() {
                        *sg = "error".to_string();
                    }
                    if let Ok(mut eg) = supervisor.last_error.lock() {
                        *eg = Some(msg.to_string());
                    }
                    supervisor.push_log(
                        &app,
                        CoreLogEntry {
                            timestamp: mihomo_api::current_hms(),
                            level: "error".to_string(),
                            message: msg.to_string(),
                        },
                    );
                    let _ = app.emit(
                        "vpn-state-changed",
                        VpnStateEvent {
                            state: "error".to_string(),
                            running: false,
                            permission_granted: supervisor
                                .vpn_permission_granted
                                .load(Ordering::Relaxed),
                            mixed_port: *supervisor
                                .active_mixed_port
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()),
                            last_error: Some(msg.to_string()),
                        },
                    );
                    supervisor.emit_status(&app);
                    let _ = app.emit("core-watchdog-alert", msg.to_string());
                    break;
                }
            }
        });
    }

    pub async fn stop_core_internal<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        emit_disconnected: bool,
    ) {
        self.is_connected.store(false, Ordering::SeqCst);
        self.stop_streams_only();

        let ctrl_port = *self
            .active_controller_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mixed_port = *self
            .active_mixed_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let secret = self
            .session_secret
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        let _ = mihomo_api::close_all_connections(ctrl_port, &secret).await;

        if let Some(bridge) = app.try_state::<AetherVpnBridge<R>>() {
            let _ = bridge.stop_vpn().await;
        }

        if let Ok(mut md5_guard) = self.last_applied_md5.lock() {
            *md5_guard = None;
        }
        if let Ok(mut tun_guard) = self.last_tun_signature.lock() {
            *tun_guard = None;
        }

        if emit_disconnected {
            if let Ok(mut sg) = self.connection_state.lock() {
                *sg = "disconnected".to_string();
            }
            if let Ok(mut eg) = self.last_error.lock() {
                *eg = None;
            }
            let _ = app.emit(
                "vpn-state-changed",
                VpnStateEvent {
                    state: "disconnected".to_string(),
                    running: false,
                    permission_granted: self.vpn_permission_granted.load(Ordering::Relaxed),
                    mixed_port,
                    last_error: None,
                },
            );
            self.emit_status(app);
        }
    }

    pub async fn emergency_network_reset<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<CoreStatusPayload, String> {
        self.stop_core_internal(app, true).await;
        self.push_log(
            app,
            CoreLogEntry {
                timestamp: mihomo_api::current_hms(),
                level: "info".to_string(),
                message: "Аварийный сброс сети выполнен: туннель и ядро остановлены.".to_string(),
            },
        );
        Ok(self.snapshot_status())
    }
}
