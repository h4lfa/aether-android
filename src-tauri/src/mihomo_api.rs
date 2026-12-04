use futures_util::StreamExt;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficPayload {
    pub up: u64,
    pub down: u64,
    pub up_total: u64,
    pub down_total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreLogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

fn local_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| format!("Ошибка создания HTTP-клиента: {}", e))
}

pub async fn check_version(port: u16, secret: &str) -> Result<String, String> {
    let client = local_client()?;
    let url = format!("http://127.0.0.1:{}/version", port);
    let resp = client
        .get(&url)
        .bearer_auth(secret)
        .send()
        .await
        .map_err(|e| format!("Контроллер mihomo недоступен: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Ошибка ответа контроллера: HTTP {}", resp.status()));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Ошибка чтения ответа /version: {}", e))?;
    Ok(val
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string())
}

pub async fn reload_configs_force(port: u16, secret: &str, config_path: &str) -> Result<(), String> {
    let client = local_client()?;
    let url = format!("http://127.0.0.1:{}/configs?force=true", port);
    let resp = client
        .put(&url)
        .bearer_auth(secret)
        .json(&json!({ "path": config_path }))
        .send()
        .await
        .map_err(|e| format!("Ошибка PUT /configs: {}", e))?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Ядро отклонило конфиг: {}", body));
    }
    Ok(())
}

pub async fn patch_mode(port: u16, secret: &str, mode: &str) -> Result<(), String> {
    let client = local_client()?;
    let url = format!("http://127.0.0.1:{}/configs", port);
    let resp = client
        .patch(&url)
        .bearer_auth(secret)
        .json(&json!({ "mode": mode }))
        .send()
        .await
        .map_err(|e| format!("Ошибка PATCH /configs: {}", e))?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Не удалось переключить режим в ядре: {}", body));
    }
    Ok(())
}

pub async fn close_all_connections(port: u16, secret: &str) -> Result<(), String> {
    let client = local_client()?;
    let url = format!("http://127.0.0.1:{}/connections", port);
    let _ = client.delete(&url).bearer_auth(secret).send().await;
    Ok(())
}

pub async fn close_connection(port: u16, secret: &str, id: &str) -> Result<(), String> {
    let client = local_client()?;
    let url = format!("http://127.0.0.1:{}/connections/{}", port, id);
    let resp = client
        .delete(&url)
        .bearer_auth(secret)
        .send()
        .await
        .map_err(|e| format!("Ошибка закрытия соединения: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    Ok(())
}

pub async fn flush_dns_cache(port: u16, secret: &str) -> Result<(), String> {
    let client = local_client()?;
    let _ = client
        .post(format!("http://127.0.0.1:{}/cache/dns/flush", port))
        .bearer_auth(secret)
        .send()
        .await;
    let _ = client
        .post(format!("http://127.0.0.1:{}/cache/fakeip/flush", port))
        .bearer_auth(secret)
        .send()
        .await;
    Ok(())
}

pub async fn get_proxies(port: u16, secret: &str) -> Result<Value, String> {
    let client = local_client()?;
    let url = format!("http://127.0.0.1:{}/proxies", port);
    let resp = client
        .get(&url)
        .bearer_auth(secret)
        .send()
        .await
        .map_err(|e| format!("Ошибка GET /proxies: {}", e))?;
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Ошибка разбора /proxies: {}", e))
}

pub async fn select_proxy(port: u16, secret: &str, group: &str, name: &str) -> Result<(), String> {
    let client = local_client()?;
    let encoded_group = utf8_percent_encode(group, NON_ALPHANUMERIC).to_string();
    let url = format!("http://127.0.0.1:{}/proxies/{}", port, encoded_group);
    let resp = client
        .put(&url)
        .bearer_auth(secret)
        .json(&json!({ "name": name }))
        .send()
        .await
        .map_err(|e| format!("Ошибка PUT /proxies: {}", e))?;
    if !resp.status().is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Не удалось выбрать узел: {}", text));
    }
    Ok(())
}

pub async fn test_proxy_delay(
    port: u16,
    secret: &str,
    name: &str,
    test_url: &str,
    timeout_ms: u32,
) -> Result<u64, String> {
    let client = local_client()?;
    let encoded_name = utf8_percent_encode(name, NON_ALPHANUMERIC).to_string();
    let resp = client
        .get(format!("http://127.0.0.1:{}/proxies/{}/delay", port, encoded_name))
        .query(&[("url", test_url), ("timeout", &timeout_ms.to_string())])
        .bearer_auth(secret)
        .send()
        .await
        .map_err(|e| format!("Ошибка теста задержки: {}", e))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Узел не ответил: {}", body));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Ошибка ответа delay: {}", e))?;
    val.get("delay")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "Поле delay отсутствует в ответе".to_string())
}

/// Fetches current external IP strictly from Rust `reqwest` (never browser `fetch()`).
pub async fn fetch_external_ip(mixed_port: Option<u16>) -> Result<String, String> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(5));
    if let Some(port) = mixed_port {
        let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{}", port))
            .map_err(|e| format!("Ошибка настройки прокси клиента: {}", e))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    let client = builder
        .build()
        .map_err(|e| format!("Ошибка HTTP-клиента: {}", e))?;

    let endpoints = ["https://api.ipify.org?format=json", "https://ifconfig.me/ip"];
    for ep in endpoints {
        if let Ok(resp) = client.get(ep).send().await {
            if resp.status().is_success() {
                if let Ok(text) = resp.text().await {
                    if let Ok(json_val) = serde_json::from_str::<Value>(&text) {
                        if let Some(ip) = json_val.get("ip").and_then(|v| v.as_str()) {
                            return Ok(ip.trim().to_string());
                        }
                    }
                    let trimmed = text.trim();
                    if !trimmed.is_empty() && trimmed.len() <= 64 {
                        return Ok(trimmed.to_string());
                    }
                }
            }
        }
    }
    Err("Не удалось определить внешний IP-адрес".to_string())
}

pub fn spawn_ws_streams<R: tauri::Runtime>(
    app: AppHandle<R>,
    port: u16,
    secret: String,
    generation: u64,
    active_gen: Arc<AtomicU64>,
    is_connected: Arc<AtomicBool>,
    window_visible: Arc<AtomicBool>,
    push_log: Arc<dyn Fn(CoreLogEntry) + Send + Sync>,
) {
    // 1. /traffic + /connections stream (auto-paused when window is hidden to tray)
    let app_t = app.clone();
    let secret_t = secret.clone();
    let gen_t = active_gen.clone();
    let conn_t = is_connected.clone();
    let vis_t = window_visible.clone();

    tokio::spawn(async move {
        let mut up_total = 0u64;
        let mut down_total = 0u64;

        while conn_t.load(Ordering::Relaxed) && gen_t.load(Ordering::Relaxed) == generation {
            if !vis_t.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(400)).await;
                continue;
            }

            let url = format!("ws://127.0.0.1:{}/traffic?token={}", port, secret_t);
            if let Ok((mut ws, _)) = connect_async(&url).await {
                let mut last_emit = Instant::now() - Duration::from_secs(2);
                while conn_t.load(Ordering::Relaxed)
                    && gen_t.load(Ordering::Relaxed) == generation
                    && vis_t.load(Ordering::Relaxed)
                {
                    match tokio::time::timeout(Duration::from_secs(2), ws.next()).await {
                        Ok(Some(Ok(Message::Text(txt)))) => {
                            if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                                let up = v.get("up").and_then(|x| x.as_u64()).unwrap_or(0);
                                let down = v.get("down").and_then(|x| x.as_u64()).unwrap_or(0);
                                up_total = up_total.saturating_add(up);
                                down_total = down_total.saturating_add(down);

                                if last_emit.elapsed() >= Duration::from_millis(950) {
                                    last_emit = Instant::now();
                                    let _ = app_t.emit(
                                        "core-traffic",
                                        TrafficPayload {
                                            up,
                                            down,
                                            up_total,
                                            down_total,
                                        },
                                    );
                                }
                            }
                        }
                        Ok(Some(Ok(Message::Close(_)))) | Ok(None) => break,
                        Ok(Some(Err(_))) => break,
                        _ => {}
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
    });

    // 2. /connections?interval=1000 stream (auto-paused when window is hidden)
    let app_c = app.clone();
    let secret_c = secret.clone();
    let gen_c = active_gen.clone();
    let conn_c = is_connected.clone();
    let vis_c = window_visible.clone();

    tokio::spawn(async move {
        while conn_c.load(Ordering::Relaxed) && gen_c.load(Ordering::Relaxed) == generation {
            if !vis_c.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(400)).await;
                continue;
            }

            let url = format!(
                "ws://127.0.0.1:{}/connections?interval=1000&token={}",
                port, secret_c
            );
            if let Ok((mut ws, _)) = connect_async(&url).await {
                while conn_c.load(Ordering::Relaxed)
                    && gen_c.load(Ordering::Relaxed) == generation
                    && vis_c.load(Ordering::Relaxed)
                {
                    match tokio::time::timeout(Duration::from_secs(3), ws.next()).await {
                        Ok(Some(Ok(Message::Text(txt)))) => {
                            if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                                let _ = app_c.emit("core-connections", v);
                            }
                        }
                        Ok(Some(Ok(Message::Close(_)))) | Ok(None) => break,
                        Ok(Some(Err(_))) => break,
                        _ => {}
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
    });

    // 3. /logs?level=info&format=structured stream
    let gen_l = active_gen;
    let conn_l = is_connected;
    tokio::spawn(async move {
        while conn_l.load(Ordering::Relaxed) && gen_l.load(Ordering::Relaxed) == generation {
            let url = format!(
                "ws://127.0.0.1:{}/logs?level=info&format=structured&token={}",
                port, secret
            );
            if let Ok((mut ws, _)) = connect_async(&url).await {
                while conn_l.load(Ordering::Relaxed) && gen_l.load(Ordering::Relaxed) == generation
                {
                    match tokio::time::timeout(Duration::from_secs(5), ws.next()).await {
                        Ok(Some(Ok(Message::Text(txt)))) => {
                            if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                                let level = v
                                    .get("type")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("info")
                                    .to_string();
                                let payload = v
                                    .get("payload")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                if !payload.is_empty() {
                                    push_log(CoreLogEntry {
                                        timestamp: current_hms(),
                                        level,
                                        message: payload,
                                    });
                                }
                            }
                        }
                        Ok(Some(Ok(Message::Close(_)))) | Ok(None) => break,
                        Ok(Some(Err(_))) => break,
                        _ => {}
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
    });
}

pub fn current_hms() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day_secs = secs % 86400;
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    let s = day_secs % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}
