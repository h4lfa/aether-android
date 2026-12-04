pub mod config_gen;
pub mod importer;
pub mod mihomo_api;
pub mod route_finder;
pub mod rules_mrs;
pub mod supervisor;
pub mod tls_fragment;
pub mod vpn_plugin;
pub mod warp;

use config_gen::{CoreConfigOptions, CATEGORY_GROUPS, DEFAULT_CONTROLLER_PORT, DEFAULT_MIXED_PORT};
use importer::{ImportOptions, SubscriptionProfile};
use mihomo_api::CoreLogEntry;
use route_finder::{CustomDomainRule, DiagnoseRouteResult, SmartDnsTestResult};
use rules_mrs::MrsCacheStatus;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use supervisor::{CoreStatusPayload, CoreSupervisor};
use tauri::{AppHandle, Emitter, Manager, State};
use vpn_plugin::{AetherVpnBridge, InstalledAppInfo, SafeAreaInsets, VpnPermissionState};
use warp::{ScannedEndpoint, WarpConstructorSettings, WarpExportBundle, WarpStateStore};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppBootstrapState {
    pub version: String,
    pub routing_mode: String,
    pub proxy_mode: String,
    pub connection_state: String,
    pub app_data_dir: String,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub vpn_permission_granted: bool,
    pub config_options: CoreConfigOptions,
    pub pending_deep_link: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryItemState {
    pub name: String,
    pub default_target: String,
    pub current: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStatePayload {
    pub categories: Vec<CategoryItemState>,
    pub node_delays: HashMap<String, u64>,
}

#[tauri::command]
async fn get_bootstrap_state(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<AppBootstrapState, String> {
    supervisor.sync_from_native_status(&app).await;

    let mut pending_deep_link = supervisor.take_pending_deep_link();
    if pending_deep_link.is_none() {
        if let Some(bridge) = app.try_state::<AetherVpnBridge<tauri::Wry>>() {
            if let Ok(Some(url)) = bridge.get_pending_deep_link().await {
                pending_deep_link = Some(url);
            }
        }
    }

    let app_data_dir = app
        .path()
        .app_data_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let opts = supervisor
        .config_options
        .lock()
        .map_err(|_| "Ошибка чтения конфигурации".to_string())?
        .clone();
    let status = supervisor.snapshot_status();

    Ok(AppBootstrapState {
        version: env!("CARGO_PKG_VERSION").to_string(),
        routing_mode: status.routing_mode,
        proxy_mode: status.proxy_mode,
        connection_state: status.connection_state,
        app_data_dir,
        mixed_port: status.mixed_port,
        controller_port: status.controller_port,
        vpn_permission_granted: status.vpn_permission_granted,
        config_options: opts,
        pending_deep_link,
    })
}

#[tauri::command]
async fn start_core(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<CoreStatusPayload, String> {
    supervisor.start_or_apply(&app).await
}

#[tauri::command]
async fn stop_core(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<CoreStatusPayload, String> {
    supervisor.stop_core_internal(&app, true).await;
    Ok(supervisor.snapshot_status())
}

#[tauri::command]
async fn set_routing_mode(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    mode: String,
) -> Result<String, String> {
    let normalized = match mode.as_str() {
        "rule" | "global" | "direct" => mode,
        _ => return Err("Неизвестный режим маршрутизации".to_string()),
    };

    if let Ok(mut opts) = supervisor.config_options.lock() {
        opts.routing_mode = normalized.clone();
        if let Ok(dir) = app.path().app_data_dir() {
            let _ = config_gen::save_core_options(&dir, &opts);
        }
    }

    if supervisor.is_connected.load(Ordering::Relaxed) {
        let port = *supervisor
            .active_controller_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let secret = supervisor
            .session_secret
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        mihomo_api::patch_mode(port, &secret, &normalized).await?;
    }

    let _ = app.emit("routing-mode-changed", normalized.clone());
    supervisor.emit_status(&app);
    Ok(normalized)
}

#[tauri::command]
async fn update_core_options(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    options: CoreConfigOptions,
    apply_now: bool,
) -> Result<CoreStatusPayload, String> {
    let mut sanitized = options;
    if !sanitized.doh_url.trim().is_empty() {
        sanitized.doh_url = config_gen::normalize_dns_entry(&sanitized.doh_url)?;
    }
    if sanitized.smart_dns_ai_enabled || !sanitized.smart_dns_ai_url.trim().is_empty() {
        sanitized.smart_dns_ai_url = config_gen::normalize_dns_entry(&sanitized.smart_dns_ai_url)?;
    }

    if let Ok(dir) = app.path().app_data_dir() {
        config_gen::save_core_options(&dir, &sanitized)?;
    }

    if let Ok(mut guard) = supervisor.config_options.lock() {
        *guard = sanitized;
    }

    if apply_now && supervisor.is_connected.load(Ordering::Relaxed) {
        return supervisor.start_or_apply(&app).await;
    }

    supervisor.emit_status(&app);
    Ok(supervisor.snapshot_status())
}

#[tauri::command]
async fn emergency_network_reset(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<CoreStatusPayload, String> {
    supervisor.emergency_network_reset(&app).await
}

#[tauri::command]
async fn flush_dns_caches(supervisor: State<'_, CoreSupervisor>) -> Result<bool, String> {
    if supervisor.is_connected.load(Ordering::Relaxed) {
        let port = *supervisor
            .active_controller_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let secret = supervisor
            .session_secret
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let _ = mihomo_api::flush_dns_cache(port, &secret).await;
    }
    Ok(true)
}

#[tauri::command]
async fn close_core_connection(
    supervisor: State<'_, CoreSupervisor>,
    id: String,
) -> Result<(), String> {
    let port = *supervisor
        .active_controller_port
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let secret = supervisor
        .session_secret
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    mihomo_api::close_connection(port, &secret, &id).await
}

#[tauri::command]
fn get_core_logs(supervisor: State<'_, CoreSupervisor>) -> Vec<CoreLogEntry> {
    supervisor
        .logs
        .lock()
        .map(|buf| buf.iter().cloned().collect())
        .unwrap_or_default()
}

#[tauri::command]
fn clear_core_logs(supervisor: State<'_, CoreSupervisor>) {
    if let Ok(mut buf) = supervisor.logs.lock() {
        buf.clear();
    }
}

#[tauri::command]
async fn get_external_ip(supervisor: State<'_, CoreSupervisor>) -> Result<String, String> {
    let connected = supervisor.is_connected.load(Ordering::Relaxed);
    let mixed = if connected {
        Some(
            *supervisor
                .active_mixed_port
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    } else {
        None
    };
    mihomo_api::fetch_external_ip(mixed).await
}

#[tauri::command]
fn get_device_hwid(app: AppHandle) -> Result<String, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    Ok(importer::get_or_create_hwid(&dir))
}

#[tauri::command]
fn get_profiles(app: AppHandle) -> Result<Vec<SubscriptionProfile>, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    Ok(importer::load_profiles(&dir).profiles)
}

#[tauri::command]
async fn import_subscription(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    input: String,
    mut options: ImportOptions,
    user_agent: Option<String>,
) -> Result<SubscriptionProfile, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    if let Some(ua) = user_agent.filter(|s| !s.trim().is_empty()) {
        options.user_agent_mode = Some(ua);
    }
    let (ua_chain, is_manual_ua) = importer::resolve_ua_chain(options.user_agent_mode.as_deref());
    let hwid_desc = if !options.send_hwid {
        "выкл".to_string()
    } else if let Some(custom) = options.hwid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let short: String = custom.chars().take(8).collect();
        format!("свой ({}…)", short)
    } else {
        "авто".to_string()
    };
    supervisor.push_log(
        &app,
        CoreLogEntry {
            timestamp: mihomo_api::current_hms(),
            level: "info".to_string(),
            message: if is_manual_ua {
                format!(
                    "Импорт подписки: выбранный User-Agent {}, X-HWID: {}",
                    ua_chain[0], hwid_desc
                )
            } else {
                format!(
                    "Импорт подписки: режим Auto-UA ({}), X-HWID: {}",
                    ua_chain.join(" → "),
                    hwid_desc
                )
            },
        },
    );
    let active_mixed = if supervisor.is_connected.load(Ordering::Relaxed) {
        Some(
            *supervisor
                .active_mixed_port
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    } else {
        None
    };
    let profile = importer::import_subscription_flow(&dir, input, options, active_mixed).await?;
    if supervisor.is_connected.load(Ordering::Relaxed) {
        let _ = supervisor.start_or_apply(&app).await;
    }
    Ok(profile)
}

#[tauri::command]
async fn refresh_subscription(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    profile_id: String,
    mut options: ImportOptions,
    user_agent: Option<String>,
) -> Result<SubscriptionProfile, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    if let Some(ua) = user_agent.filter(|s| !s.trim().is_empty()) {
        options.user_agent_mode = Some(ua);
    }
    let store = importer::load_profiles(&dir);
    let existing = store
        .profiles
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| "Профиль подписки не найден".to_string())?;
    if !existing.is_url {
        return Err("Локальный профиль без URL нельзя обновить по сети".to_string());
    }
    let active_mixed = if supervisor.is_connected.load(Ordering::Relaxed) {
        Some(
            *supervisor
                .active_mixed_port
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    } else {
        None
    };
    let updated =
        importer::import_subscription_flow(&dir, existing.source, options, active_mixed).await?;
    if supervisor.is_connected.load(Ordering::Relaxed) {
        let _ = supervisor.start_or_apply(&app).await;
    }
    Ok(updated)
}

#[tauri::command]
async fn delete_subscription(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    profile_id: String,
) -> Result<Vec<SubscriptionProfile>, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    let mut store = importer::load_profiles(&dir);
    store.profiles.retain(|p| p.id != profile_id);
    importer::save_profiles(&dir, &store)?;
    if supervisor.is_connected.load(Ordering::Relaxed) {
        let _ = supervisor.start_or_apply(&app).await;
    }
    Ok(store.profiles)
}

#[tauri::command]
async fn get_category_state(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<CategoryStatePayload, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    let imported = config_gen::collect_all_imported_proxies(&dir);
    let choices = config_gen::load_category_choices(&dir);
    let local_proxy_enabled = supervisor
        .config_options
        .lock()
        .map(|g| g.local_proxy_enabled)
        .unwrap_or(false);

    let mut live_map: HashMap<String, String> = HashMap::new();
    let mut node_delays: HashMap<String, u64> = HashMap::new();

    if supervisor.is_connected.load(Ordering::Relaxed) {
        let port = *supervisor
            .active_controller_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let secret = supervisor
            .session_secret
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if let Ok(json) = mihomo_api::get_proxies(port, &secret).await {
            if let Some(map) = json.get("proxies").and_then(|v| v.as_object()) {
                for (name, val) in map {
                    if let Some(now) = val.get("now").and_then(|v| v.as_str()) {
                        live_map.insert(name.clone(), now.to_string());
                    }
                    if let Some(hist) = val.get("history").and_then(|h| h.as_array()) {
                        if let Some(delay) = hist
                            .last()
                            .and_then(|e| e.get("delay"))
                            .and_then(|d| d.as_u64())
                        {
                            if delay > 0 {
                                node_delays.insert(name.clone(), delay);
                            }
                        }
                    }
                }
            }
        }
    }

    let warp_settings = warp::load_warp_settings(&dir);
    let warp_bundle = if warp_settings.enabled {
        let warp_state = warp::load_warp_state(&dir);
        warp::build_warp_mihomo_proxies(&warp_state, &warp_settings).ok()
    } else {
        None
    };

    let mut categories = Vec::new();
    for (cat_name, default_target) in CATEGORY_GROUPS {
        let mut options = Vec::new();
        if *default_target == "DIRECT" {
            options.push("DIRECT".to_string());
            options.push("PROXY".to_string());
        } else {
            options.push("PROXY".to_string());
            options.push("DIRECT".to_string());
        }
        if let Some(ref wb) = warp_bundle {
            if wb.has_fallback_group && !options.iter().any(|x| x == "WARP") {
                options.push("WARP".to_string());
            }
            for (wn, _) in &wb.proxies {
                if !options.iter().any(|x| x == wn) {
                    options.push(wn.clone());
                }
            }
        }
        if local_proxy_enabled {
            options.push("LOCAL-PROXY".to_string());
        }
        for p in &imported {
            if !options.iter().any(|x| x == &p.name) {
                options.push(p.name.clone());
            }
        }

        let current = live_map
            .get(*cat_name)
            .cloned()
            .or_else(|| choices.get(*cat_name).cloned())
            .filter(|c| options.iter().any(|x| x == c))
            .unwrap_or_else(|| (*default_target).to_string());

        categories.push(CategoryItemState {
            name: (*cat_name).to_string(),
            default_target: (*default_target).to_string(),
            current,
            options,
        });
    }

    Ok(CategoryStatePayload {
        categories,
        node_delays,
    })
}

#[tauri::command]
async fn select_category_proxy(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    group: String,
    target: String,
) -> Result<bool, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    let mut choices = config_gen::load_category_choices(&dir);
    choices.insert(group.clone(), target.clone());
    config_gen::save_category_choices(&dir, &choices)?;

    if supervisor.is_connected.load(Ordering::Relaxed) {
        let port = *supervisor
            .active_controller_port
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let secret = supervisor
            .session_secret
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        mihomo_api::select_proxy(port, &secret, &group, &target).await?;
    }
    Ok(true)
}

#[tauri::command]
async fn test_proxies_delay(
    supervisor: State<'_, CoreSupervisor>,
    names: Vec<String>,
) -> Result<HashMap<String, u64>, String> {
    if !supervisor.is_connected.load(Ordering::Relaxed) {
        return Err("Подключите ядро mihomo для замера задержки узлов".to_string());
    }
    let port = *supervisor
        .active_controller_port
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let secret = supervisor
        .session_secret
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let mut handles = Vec::new();
    for name in names {
        let sec = secret.clone();
        handles.push(tokio::spawn(async move {
            let res = mihomo_api::test_proxy_delay(
                port,
                &sec,
                &name,
                "https://www.gstatic.com/generate_204",
                5000,
            )
            .await;
            (name, res)
        }));
    }

    let mut results = HashMap::new();
    for h in handles {
        if let Ok((name, Ok(ms))) = h.await {
            results.insert(name, ms);
        }
    }
    Ok(results)
}

#[tauri::command]
async fn diagnose_route(
    supervisor: State<'_, CoreSupervisor>,
    domain: String,
) -> Result<DiagnoseRouteResult, String> {
    let connected = supervisor.is_connected.load(Ordering::Relaxed);
    let ctrl_port = *supervisor
        .active_controller_port
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mixed_port = *supervisor
        .active_mixed_port
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let secret = supervisor
        .session_secret
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    route_finder::diagnose_domain(&domain, connected, ctrl_port, mixed_port, &secret).await
}

#[tauri::command]
async fn pin_domain_route(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    domain: String,
    target: String,
) -> Result<Vec<CustomDomainRule>, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    let clean_domain = domain
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if clean_domain.is_empty() {
        return Err("Некорректный домен".to_string());
    }

    let mut rules = route_finder::load_custom_rules(&dir);
    rules.retain(|r| r.domain != clean_domain);
    rules.insert(
        0,
        CustomDomainRule {
            domain: clean_domain,
            target,
        },
    );
    route_finder::save_custom_rules(&dir, &rules)?;

    if supervisor.is_connected.load(Ordering::Relaxed) {
        let _ = supervisor.start_or_apply(&app).await;
    }
    Ok(rules)
}

#[tauri::command]
fn get_custom_rules(app: AppHandle) -> Result<Vec<CustomDomainRule>, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    Ok(route_finder::load_custom_rules(&dir))
}

#[tauri::command]
async fn delete_custom_rule(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    domain: String,
) -> Result<Vec<CustomDomainRule>, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    let mut rules = route_finder::load_custom_rules(&dir);
    rules.retain(|r| r.domain != domain);
    route_finder::save_custom_rules(&dir, &rules)?;

    if supervisor.is_connected.load(Ordering::Relaxed) {
        let _ = supervisor.start_or_apply(&app).await;
    }
    Ok(rules)
}

#[tauri::command]
fn get_mrs_status(app: AppHandle) -> Result<MrsCacheStatus, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    Ok(rules_mrs::get_mrs_status(&dir))
}

#[tauri::command]
async fn sync_mrs_now(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<MrsCacheStatus, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    let status = rules_mrs::sync_mrs_rules(&dir, true).await?;
    if supervisor.is_connected.load(Ordering::Relaxed) {
        let _ = supervisor.start_or_apply(&app).await;
    }
    Ok(status)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WarpStateBundle {
    pub state: WarpStateStore,
    pub settings: WarpConstructorSettings,
}

#[tauri::command]
fn get_warp_state(app: AppHandle) -> Result<WarpStateBundle, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    Ok(WarpStateBundle {
        state: warp::load_warp_state(&dir),
        settings: warp::load_warp_settings(&dir),
    })
}

#[tauri::command]
async fn register_warp(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    force: bool,
    api_mirror: Option<String>,
) -> Result<WarpStateStore, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    let active_mixed_port = if supervisor.is_connected.load(Ordering::Relaxed) {
        supervisor.active_mixed_port.lock().ok().map(|p| *p)
    } else {
        None
    };
    let effective_mirror = api_mirror.filter(|s| !s.trim().is_empty()).or_else(|| {
        let saved = warp::load_warp_settings(&dir).api_mirror;
        if saved.trim().is_empty() {
            None
        } else {
            Some(saved)
        }
    });
    let (state, method_logs) = warp::register_warp_accounts(
        &dir,
        force,
        effective_mirror.as_deref(),
        active_mixed_port,
    )
    .await?;
    for message in method_logs {
        supervisor.push_log(
            &app,
            CoreLogEntry {
                timestamp: mihomo_api::current_hms(),
                level: "info".to_string(),
                message,
            },
        );
    }
    Ok(state)
}

#[tauri::command]
async fn scan_warp_endpoints(
    app: AppHandle,
    mode: String,
) -> Result<Vec<ScannedEndpoint>, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    warp::scan_warp_endpoints(&dir, &mode).await
}

#[tauri::command]
async fn apply_warp_settings(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
    settings: WarpConstructorSettings,
    start_core_now: bool,
) -> Result<CoreStatusPayload, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;

    if settings.enabled {
        let active_mixed_port = if supervisor.is_connected.load(Ordering::Relaxed) {
            supervisor.active_mixed_port.lock().ok().map(|p| *p)
        } else {
            None
        };
        let mirror_opt = if settings.api_mirror.trim().is_empty() {
            None
        } else {
            Some(settings.api_mirror.as_str())
        };
        let (_, method_logs) =
            warp::register_warp_accounts(&dir, false, mirror_opt, active_mixed_port).await?;
        for message in method_logs {
            supervisor.push_log(
                &app,
                CoreLogEntry {
                    timestamp: mihomo_api::current_hms(),
                    level: "info".to_string(),
                    message,
                },
            );
        }
    }
    warp::save_warp_settings(&dir, &settings)?;

    if start_core_now || supervisor.is_connected.load(Ordering::Relaxed) {
        return supervisor.start_or_apply(&app).await;
    }
    Ok(supervisor.snapshot_status())
}

#[tauri::command]
fn export_warp_configs(
    app: AppHandle,
    settings: WarpConstructorSettings,
) -> Result<WarpExportBundle, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Ошибка каталога данных: {}", e))?;
    warp::export_warp_configs(&dir, &settings)
}

#[tauri::command]
async fn test_smart_dns(dns_url: String) -> Result<SmartDnsTestResult, String> {
    route_finder::test_smart_dns_endpoint(dns_url).await
}

#[tauri::command]
async fn open_external_url(app: AppHandle, url: String) -> Result<bool, String> {
    let trimmed = url.trim().to_string();
    if !trimmed.starts_with("https://") || trimmed.len() <= 8 {
        return Err("Разрешены только безопасные ссылки, начинающиеся с https://".to_string());
    }
    if let Some(bridge) = app.try_state::<AetherVpnBridge<tauri::Wry>>() {
        return bridge.open_external_url(trimmed).await;
    }
    Ok(false)
}

#[tauri::command]
async fn check_vpn_permission(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<VpnPermissionState, String> {
    let bridge = app
        .try_state::<AetherVpnBridge<tauri::Wry>>()
        .ok_or_else(|| "Плагин AetherVpnPlugin не инициализирован".to_string())?;
    let state = bridge.check_vpn_permission().await?;
    supervisor
        .vpn_permission_granted
        .store(state.granted, Ordering::SeqCst);
    supervisor.emit_status(&app);
    Ok(state)
}

#[tauri::command]
async fn request_vpn_permission(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<VpnPermissionState, String> {
    let bridge = app
        .try_state::<AetherVpnBridge<tauri::Wry>>()
        .ok_or_else(|| "Плагин AetherVpnPlugin не инициализирован".to_string())?;
    let state = bridge.request_vpn_permission().await?;
    supervisor
        .vpn_permission_granted
        .store(state.granted, Ordering::SeqCst);
    supervisor.emit_status(&app);
    Ok(state)
}

#[tauri::command]
async fn get_installed_apps(app: AppHandle) -> Result<Vec<InstalledAppInfo>, String> {
    let bridge = app
        .try_state::<AetherVpnBridge<tauri::Wry>>()
        .ok_or_else(|| "Плагин AetherVpnPlugin не инициализирован".to_string())?;
    bridge.get_installed_apps().await
}

#[tauri::command]
async fn consume_pending_deep_link(
    app: AppHandle,
    supervisor: State<'_, CoreSupervisor>,
) -> Result<Option<String>, String> {
    if let Some(url) = supervisor.take_pending_deep_link() {
        return Ok(Some(url));
    }
    if let Some(bridge) = app.try_state::<AetherVpnBridge<tauri::Wry>>() {
        return bridge.get_pending_deep_link().await;
    }
    Ok(None)
}

#[tauri::command]
fn set_app_visibility(supervisor: State<'_, CoreSupervisor>, visible: bool) {
    supervisor.app_visible.store(visible, Ordering::SeqCst);
}

#[tauri::command]
async fn get_safe_area_insets(app: AppHandle) -> Result<SafeAreaInsets, String> {
    if let Some(bridge) = app.try_state::<AetherVpnBridge<tauri::Wry>>() {
        return bridge.get_safe_area_insets().await;
    }
    Ok(SafeAreaInsets {
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_deep_link::init())
        .manage(CoreSupervisor::default())
        .plugin(vpn_plugin::init())
        .setup(|app| {
            let supervisor = app.state::<CoreSupervisor>();
            if let Ok(app_data_dir) = app.path().app_data_dir() {
                let loaded_opts = config_gen::load_core_options(&app_data_dir);
                if let Ok(mut guard) = supervisor.config_options.lock() {
                    *guard = loaded_opts.clone();
                }

                let secret = supervisor
                    .ensure_persistent_secret(app.handle())
                    .unwrap_or_else(|_| config_gen::load_or_create_controller_secret(&app_data_dir));

                if !app_data_dir.join("config.yaml").exists() {
                    let _ = config_gen::build_and_write_config(
                        &app_data_dir,
                        &loaded_opts,
                        &secret,
                        Some(DEFAULT_MIXED_PORT),
                        Some(DEFAULT_CONTROLLER_PORT),
                        false,
                    );
                }

                let dir_clone = app_data_dir.clone();
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = rules_mrs::sync_mrs_rules(&dir_clone, false).await;
                    let sup = app_handle.state::<CoreSupervisor>();
                    sup.sync_from_native_status(&app_handle).await;
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            start_core,
            stop_core,
            set_routing_mode,
            update_core_options,
            emergency_network_reset,
            flush_dns_caches,
            close_core_connection,
            get_core_logs,
            clear_core_logs,
            get_external_ip,
            get_device_hwid,
            get_profiles,
            import_subscription,
            refresh_subscription,
            delete_subscription,
            get_category_state,
            select_category_proxy,
            test_proxies_delay,
            diagnose_route,
            pin_domain_route,
            get_custom_rules,
            delete_custom_rule,
            get_mrs_status,
            sync_mrs_now,
            get_warp_state,
            register_warp,
            scan_warp_endpoints,
            apply_warp_settings,
            export_warp_configs,
            test_smart_dns,
            open_external_url,
            check_vpn_permission,
            request_vpn_permission,
            get_installed_apps,
            consume_pending_deep_link,
            set_app_visibility,
            get_safe_area_insets,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aether Android");
}
