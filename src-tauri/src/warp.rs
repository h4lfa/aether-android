use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use p256::elliptic_curve::Generate;
use p256::pkcs8::EncodePublicKey;
use rand::rngs::OsRng;
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::Semaphore;
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret};

const CF_API_HOST: &str = "api.cloudflareclient.com";
const CF_REG_PATH: &str = "/v0a4471/reg";
const CF_USER_AGENT: &str = "WARP for Android";
const CF_CLIENT_VERSION: &str = "a-6.35-4471";
const MASQUE_SNI: &str = "consumer-masque.cloudflareclient.com";
const MASQUE_H2_FALLBACK_IP: &str = "162.159.198.2";
const MASQUE_H2_FALLBACK_PORT: u16 = 443;

// CPS QUIC Initial (>= 1200 bytes) in AmneziaWG tag syntax
const WARP_CPS_I1: &str = "<b 0xc70000000108><r 8><b 0x00004400><r 1200>";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WarpWgProfile {
    pub device_id: String,
    pub access_token: String,
    pub private_key: String,
    pub public_key: String,
    pub peer_public_key: String,
    pub address_v4: String,
    pub address_v6: String,
    pub endpoint_ip: String,
    pub endpoint_port: u16,
    pub reserved: [u8; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WarpMasqueProfile {
    pub device_id: String,
    pub access_token: String,
    pub private_key_sec1_b64: String,
    pub public_key_pkix_b64: String,
    pub peer_public_key_b64: String,
    pub address_v4: String,
    pub address_v6: String,
    pub home_endpoint_ip: String,
    pub home_endpoint_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WarpStateStore {
    pub wg: Option<WarpWgProfile>,
    pub masque: Option<WarpMasqueProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WarpConstructorSettings {
    pub enabled: bool,
    pub preset: String, // "masque_quic" | "masque_h2" | "awg_cps" | "awg_junk" | "wireguard"
    pub dns: String,
    pub endpoint_mode: String, // "auto" | "default" | "relay" | "custom"
    pub custom_endpoint: String,
    pub scanned_endpoint: String,
    pub dialer_proxy: String,
    #[serde(default)]
    pub api_mirror: String,
}

impl Default for WarpConstructorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "masque_h2".to_string(),
            dns: "1.1.1.1".to_string(),
            endpoint_mode: "default".to_string(),
            custom_endpoint: "".to_string(),
            scanned_endpoint: "".to_string(),
            dialer_proxy: "".to_string(),
            api_mirror: "".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedEndpoint {
    pub endpoint: String,
    pub ip: String,
    pub port: u16,
    pub rtt_ms: u64,
    pub transport: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WarpExportBundle {
    pub awg_conf: String,
    pub clash_yaml: String,
    pub xray_json: String,
}

pub fn load_warp_state(app_data_dir: &Path) -> WarpStateStore {
    let path = app_data_dir.join("warp_state.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<WarpStateStore>(&raw) {
            return parsed;
        }
    }
    WarpStateStore::default()
}

pub fn save_warp_state(app_data_dir: &Path, state: &WarpStateStore) -> Result<(), String> {
    fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Не удалось создать каталог данных: {}", e))?;
    let path = app_data_dir.join("warp_state.json");
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Ошибка сериализации warp_state: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Ошибка записи warp_state.json: {}", e))
}

pub fn load_warp_settings(app_data_dir: &Path) -> WarpConstructorSettings {
    let path = app_data_dir.join("warp_settings.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<WarpConstructorSettings>(&raw) {
            return parsed;
        }
    }
    WarpConstructorSettings::default()
}

pub fn save_warp_settings(
    app_data_dir: &Path,
    settings: &WarpConstructorSettings,
) -> Result<(), String> {
    fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Не удалось создать каталог данных: {}", e))?;
    let path = app_data_dir.join("warp_settings.json");
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Ошибка сериализации warp_settings: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Ошибка записи warp_settings.json: {}", e))
}

fn resolve_api_target(api_mirror: Option<&str>) -> Result<(String, u16, String), String> {
    let raw = api_mirror.unwrap_or("").trim();
    if raw.is_empty() {
        return Ok((CF_API_HOST.to_string(), 443, String::new()));
    }

    let normalized = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{}", raw)
    };

    let parsed = url::Url::parse(&normalized)
        .map_err(|e| format!("Некорректный URL зеркала API WARP '{}': {}", raw, e))?;

    if parsed.scheme() != "https" {
        return Err("Зеркало API WARP должно использовать протокол https://".to_string());
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| "В URL зеркала API WARP отсутствует имя хоста".to_string())?
        .trim_matches(|c| c == '[' || c == ']')
        .to_string();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let base_path = parsed.path().trim_end_matches('/').to_string();
    let clean_base = base_path
        .strip_suffix(CF_REG_PATH)
        .unwrap_or(&base_path)
        .to_string();

    Ok((host, port, clean_base))
}

async fn resolve_host_via_doh(host: &str, port: u16) -> Result<Vec<IpAddr>, String> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![ip]);
    }

    let mut ips: Vec<IpAddr> = Vec::new();
    if let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
    {
        let doh_urls = [
            format!("https://1.1.1.1/dns-query?name={}&type=A", host),
            format!("https://dns.google/dns-query?name={}&type=A", host),
        ];

        for doh_url in doh_urls {
            if let Ok(resp) = client
                .get(&doh_url)
                .header("Accept", "application/dns-json")
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(json) = resp.json::<JsonValue>().await {
                        if let Some(answers) = json.get("Answer").and_then(|v| v.as_array()) {
                            for ans in answers {
                                let rtype = ans.get("type").and_then(|v| v.as_u64()).unwrap_or(0);
                                if rtype == 1 {
                                    if let Some(data) = ans.get("data").and_then(|v| v.as_str()) {
                                        if let Ok(ip) = data.parse::<IpAddr>() {
                                            if !ips.contains(&ip) {
                                                ips.push(ip);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !ips.is_empty() {
                break;
            }
        }
    }

    if ips.is_empty() {
        if let Ok(addrs) = tokio::net::lookup_host((host, port)).await {
            for addr in addrs {
                let ip = addr.ip();
                if ip.is_ipv4() && !ips.contains(&ip) {
                    ips.push(ip);
                }
            }
        }
    }

    if ips.is_empty() {
        Err(format!("Не удалось разрешить IP-адрес хоста {}", host))
    } else {
        Ok(ips)
    }
}

async fn send_cf_json_request(
    method: reqwest::Method,
    api_mirror: Option<&str>,
    path_suffix: &str,
    bearer_token: Option<&str>,
    payload: &JsonValue,
    active_mixed_port: Option<u16>,
) -> Result<(JsonValue, &'static str), String> {
    let (host, port, base_path) = resolve_api_target(api_mirror)?;
    let full_path = format!("{}{}{}", base_path, CF_REG_PATH, path_suffix);
    let full_url = if port == 443 {
        format!("https://{}{}", host, full_path)
    } else {
        format!("https://{}:{}{}", host, port, full_path)
    };
    let body_str = serde_json::to_string(payload)
        .map_err(|e| format!("Ошибка сериализации JSON-запроса WARP: {}", e))?;

    let mut attempt_errors: Vec<String> = Vec::new();

    // Попытка 1: DoH-резолвинг + прямая отправка через FragmentedTlsStream (обход ТСПУ по SNI).
    let auth_header_val = bearer_token.map(|t| format!("Bearer {}", t));
    let mut raw_headers: Vec<(&str, &str)> = vec![
        ("User-Agent", CF_USER_AGENT),
        ("CF-Client-Version", CF_CLIENT_VERSION),
        ("Content-Type", "application/json; charset=UTF-8"),
    ];
    if let Some(ref auth_val) = auth_header_val {
        raw_headers.push(("Authorization", auth_val.as_str()));
    }

    match resolve_host_via_doh(&host, port).await {
        Ok(ips) => {
            for ip in ips.into_iter().take(2) {
                match crate::tls_fragment::http11_json_request(
                    ip,
                    &host,
                    port,
                    method.as_str(),
                    &full_path,
                    &raw_headers,
                    Some(&body_str),
                    Duration::from_secs(7),
                )
                .await
                {
                    Ok((status, text)) if (200..300).contains(&status) => {
                        match serde_json::from_str::<JsonValue>(&text) {
                            Ok(json) => {
                                return Ok((
                                    json,
                                    "Регистрация WARP выполнена через встроенную фрагментацию TLS ClientHello",
                                ));
                            }
                            Err(e) => {
                                attempt_errors.push(format!(
                                    "Фрагментация TLS ({}): невалидный JSON ({})",
                                    ip, e
                                ));
                            }
                        }
                    }
                    Ok((status, text)) => {
                        let snippet: String = text.chars().take(160).collect();
                        attempt_errors.push(format!(
                            "Фрагментация TLS ({}): HTTP {} {}",
                            ip, status, snippet
                        ));
                    }
                    Err(e) => {
                        attempt_errors.push(format!("Фрагментация TLS ({}): {}", ip, e));
                    }
                }
            }
        }
        Err(e) => {
            attempt_errors.push(format!("DoH-резолвинг ({}): {}", host, e));
        }
    }

    // Попытка 2: Обычный прямой HTTPS-запрос через reqwest (без системного прокси).
    if let Ok(direct_client) = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(7))
        .build()
    {
        let mut req = direct_client
            .request(method.clone(), &full_url)
            .header("User-Agent", CF_USER_AGENT)
            .header("CF-Client-Version", CF_CLIENT_VERSION)
            .header("Content-Type", "application/json; charset=UTF-8")
            .body(body_str.clone());
        if let Some(tok) = bearer_token {
            req = req.bearer_auth(tok);
        }

        match req.send().await {
            Ok(resp) => {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                if status.is_success() {
                    if let Ok(json) = serde_json::from_str::<JsonValue>(&text) {
                        return Ok((
                            json,
                            "Регистрация WARP выполнена через прямое HTTPS-соединение",
                        ));
                    }
                    attempt_errors.push("Прямой запрос: невалидный JSON в ответе Cloudflare".to_string());
                } else {
                    let snippet: String = text.chars().take(160).collect();
                    attempt_errors.push(format!("Прямой запрос: HTTP {} {}", status, snippet));
                }
            }
            Err(e) => {
                attempt_errors.push(format!("Прямой запрос: {}", e));
            }
        }
    }

    // Попытка 3: Через уже запущенное локальное ядро mihomo (если активно).
    if let Some(mixed_port) = active_mixed_port {
        if let Ok(proxy) = reqwest::Proxy::all(format!("http://127.0.0.1:{}", mixed_port)) {
            if let Ok(proxy_client) = reqwest::Client::builder()
                .proxy(proxy)
                .timeout(Duration::from_secs(8))
                .build()
            {
                let mut req = proxy_client
                    .request(method, &full_url)
                    .header("User-Agent", CF_USER_AGENT)
                    .header("CF-Client-Version", CF_CLIENT_VERSION)
                    .header("Content-Type", "application/json; charset=UTF-8")
                    .body(body_str);
                if let Some(tok) = bearer_token {
                    req = req.bearer_auth(tok);
                }

                match req.send().await {
                    Ok(resp) => {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        if status.is_success() {
                            if let Ok(json) = serde_json::from_str::<JsonValue>(&text) {
                                return Ok((
                                    json,
                                    "Регистрация WARP выполнена через активный прокси mihomo",
                                ));
                            }
                            attempt_errors.push(
                                "Через mihomo: невалидный JSON в ответе Cloudflare".to_string(),
                            );
                        } else {
                            let snippet: String = text.chars().take(160).collect();
                            attempt_errors.push(format!("Через mihomo: HTTP {} {}", status, snippet));
                        }
                    }
                    Err(e) => {
                        attempt_errors.push(format!("Через mihomo: {}", e));
                    }
                }
            }
        }
    }

    Err(format!(
        "Не удалось зарегистрировать ключ WARP на {}:\n• {}",
        host,
        attempt_errors.join("\n• ")
    ))
}

fn strip_port_zero(endpoint_raw: &str, default_port: u16) -> (String, u16) {
    let trimmed = endpoint_raw.trim();
    let without_zero = trimmed.strip_suffix(":0").unwrap_or(trimmed);
    if let Some((ip_part, port_str)) = without_zero.rsplit_once(':') {
        if !ip_part.contains(':') || ip_part.starts_with('[') {
            if let Ok(p) = port_str.parse::<u16>() {
                let clean_ip = ip_part.trim_matches(|c| c == '[' || c == ']').to_string();
                return (clean_ip, if p == 0 { default_port } else { p });
            }
        }
    }
    (
        without_zero.trim_matches(|c| c == '[' || c == ']').to_string(),
        default_port,
    )
}

fn strip_pem_headers(pem_or_b64: &str) -> String {
    pem_or_b64
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("-----BEGIN") && !l.starts_with("-----END") && !l.is_empty())
        .collect::<Vec<_>>()
        .join("")
}

fn decode_reserved_client_id(client_id_b64: &str) -> [u8; 3] {
    if let Ok(bytes) = STANDARD.decode(client_id_b64.trim()) {
        if bytes.len() >= 3 {
            return [bytes[0], bytes[1], bytes[2]];
        }
    }
    [0, 0, 0]
}

fn extract_cf_endpoint(peer: &JsonValue, default_port: u16) -> (String, u16) {
    let ep = &peer["endpoint"];
    if let Some(host) = ep.get("host").and_then(|v| v.as_str()) {
        let (ip, port) = strip_port_zero(host, default_port);
        if !ip.is_empty() && ip != "engage.cloudflareclient.com" {
            return (ip, port);
        }
    }
    if let Some(v4) = ep.get("v4").and_then(|v| v.as_str()) {
        let (ip, port) = strip_port_zero(v4, default_port);
        if !ip.is_empty() {
            return (ip, port);
        }
    }
    if let Some(host) = ep.get("host").and_then(|v| v.as_str()) {
        return strip_port_zero(host, default_port);
    }
    ("162.159.192.1".to_string(), default_port)
}

async fn register_wg_device(
    api_mirror: Option<&str>,
    active_mixed_port: Option<u16>,
) -> Result<(WarpWgProfile, &'static str), String> {
    let secret = StaticSecret::random_from_rng(OsRng);
    let public = X25519PublicKey::from(&secret);
    let priv_b64 = STANDARD.encode(secret.to_bytes());
    let pub_b64 = STANDARD.encode(public.as_bytes());
    let tos = chrono::Utc::now().to_rfc3339();

    let payload = json!({
        "key": pub_b64,
        "install_id": "",
        "fcm_token": "",
        "tos": tos,
        "model": "Android",
        "type": "Android",
        "locale": "en_US"
    });

    let (root, used_method) = send_cf_json_request(
        reqwest::Method::POST,
        api_mirror,
        "",
        None,
        &payload,
        active_mixed_port,
    )
    .await?;

    let device_id = root
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "В ответе Cloudflare WG отсутствует поле id".to_string())?
        .to_string();
    let access_token = root
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "В ответе Cloudflare WG отсутствует поле token".to_string())?
        .to_string();

    let cfg = root
        .get("config")
        .ok_or_else(|| "В ответе Cloudflare WG отсутствует config".to_string())?;
    let client_id = cfg
        .get("client_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let reserved = decode_reserved_client_id(client_id);

    let addrs = &cfg["interface"]["addresses"];
    let address_v4 = addrs
        .get("v4")
        .and_then(|v| v.as_str())
        .unwrap_or("172.16.0.2")
        .to_string();
    let address_v6 = addrs
        .get("v6")
        .and_then(|v| v.as_str())
        .unwrap_or("2606:4700:110::2")
        .to_string();

    let peer = cfg
        .get("peers")
        .and_then(|p| p.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "В ответе Cloudflare WG отсутствует peers[0]".to_string())?;

    let peer_public_key = peer
        .get("public_key")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "В ответе Cloudflare WG отсутствует peers[0].public_key".to_string())?
        .to_string();

    let (endpoint_ip, endpoint_port) = extract_cf_endpoint(peer, 2408);

    Ok((
        WarpWgProfile {
            device_id,
            access_token,
            private_key: priv_b64,
            public_key: pub_b64,
            peer_public_key,
            address_v4,
            address_v6,
            endpoint_ip,
            endpoint_port,
            reserved,
        },
        used_method,
    ))
}

async fn register_masque_device(
    api_mirror: Option<&str>,
    active_mixed_port: Option<u16>,
) -> Result<(WarpMasqueProfile, Vec<&'static str>), String> {
    // Separate Device ID #2 for MASQUE so both WG/AWG and MASQUE stay independent
    let (base_dev, wg_method) = register_wg_device(api_mirror, active_mixed_port).await?;

    let secret_key = p256::SecretKey::try_generate()
        .map_err(|e| format!("Ошибка генерации ключа P-256: {}", e))?;
    let public_key = secret_key.public_key();

    let sec1_der = secret_key
        .to_sec1_der()
        .map_err(|e| format!("Ошибка кодирования P-256 SEC1 DER: {}", e))?;
    let pkix_der = public_key
        .to_public_key_der()
        .map_err(|e| format!("Ошибка кодирования P-256 PKIX SPKI DER: {}", e))?;

    let private_key_sec1_b64 = STANDARD.encode(&*sec1_der);
    let public_key_pkix_b64 = STANDARD.encode(pkix_der.as_bytes());

    let patch_suffix = format!("/{}", base_dev.device_id);
    let patch_body = json!({
        "key": public_key_pkix_b64,
        "key_type": "secp256r1",
        "tunnel_type": "masque",
        "warp_enabled": true
    });

    let (root, patch_method) = send_cf_json_request(
        reqwest::Method::PATCH,
        api_mirror,
        &patch_suffix,
        Some(&base_dev.access_token),
        &patch_body,
        active_mixed_port,
    )
    .await?;

    let cfg = root
        .get("config")
        .ok_or_else(|| "В ответе Cloudflare MASQUE отсутствует config".to_string())?;
    let addrs = &cfg["interface"]["addresses"];
    let address_v4 = addrs
        .get("v4")
        .and_then(|v| v.as_str())
        .unwrap_or(&base_dev.address_v4)
        .to_string();
    let address_v6 = addrs
        .get("v6")
        .and_then(|v| v.as_str())
        .unwrap_or(&base_dev.address_v6)
        .to_string();

    let peer = cfg
        .get("peers")
        .and_then(|p| p.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "В ответе Cloudflare MASQUE отсутствует peers[0]".to_string())?;

    let raw_pem = peer
        .get("public_key")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "В ответе Cloudflare MASQUE отсутствует peers[0].public_key".to_string())?;
    let peer_public_key_b64 = strip_pem_headers(raw_pem);
    let (home_endpoint_ip, home_endpoint_port) = extract_cf_endpoint(peer, 443);

    Ok((
        WarpMasqueProfile {
            device_id: base_dev.device_id,
            access_token: base_dev.access_token,
            private_key_sec1_b64,
            public_key_pkix_b64,
            peer_public_key_b64,
            address_v4,
            address_v6,
            home_endpoint_ip,
            home_endpoint_port,
        },
        vec![wg_method, patch_method],
    ))
}

pub async fn register_warp_accounts(
    app_data_dir: &Path,
    force_refresh: bool,
    api_mirror: Option<&str>,
    active_mixed_port: Option<u16>,
) -> Result<(WarpStateStore, Vec<String>), String> {
    let mut state = load_warp_state(app_data_dir);
    if !force_refresh && state.wg.is_some() && state.masque.is_some() {
        return Ok((state, Vec::new()));
    }

    let mut method_logs: Vec<String> = Vec::new();
    let mut push_unique = |msg: &str| {
        if !method_logs.iter().any(|m| m == msg) {
            method_logs.push(msg.to_string());
        }
    };

    if force_refresh || state.wg.is_none() {
        let (wg, method) = register_wg_device(api_mirror, active_mixed_port).await?;
        state.wg = Some(wg);
        push_unique(method);
    }
    if force_refresh || state.masque.is_none() {
        let (masque, methods) = register_masque_device(api_mirror, active_mixed_port).await?;
        state.masque = Some(masque);
        for m in methods {
            push_unique(m);
        }
    }

    save_warp_state(app_data_dir, &state)?;
    Ok((state, method_logs))
}

// --- Pure Rust RFC 7693 BLAKE2s-128 for genuine WireGuard MAC1 generation in scanner ---
fn blake2s_128(key: &[u8], data: &[u8]) -> [u8; 16] {
    const IV: [u32; 8] = [
        0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
        0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
    ];
    const SIGMA: [[usize; 16]; 10] = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
        [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
        [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
        [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
        [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
        [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
        [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
        [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
        [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    ];

    let mut h = IV;
    h[0] ^= 0x01010000 ^ ((key.len() as u32) << 8) ^ 16;

    let mut buf = Vec::new();
    if !key.is_empty() {
        buf.extend_from_slice(key);
        buf.resize(64, 0);
    }
    buf.extend_from_slice(data);
    if buf.is_empty() {
        buf.resize(64, 0);
    }

    let blocks = (buf.len() + 63) / 64;
    for b in 0..blocks {
        let start = b * 64;
        let end = ((b + 1) * 64).min(buf.len());
        let mut block = [0u8; 64];
        block[..end - start].copy_from_slice(&buf[start..end]);

        let t = end as u64;
        let is_last = b + 1 == blocks;

        let mut v = [0u32; 16];
        v[..8].copy_from_slice(&h);
        v[8..].copy_from_slice(&IV);
        v[12] ^= t as u32;
        v[13] ^= (t >> 32) as u32;
        if is_last {
            v[14] = !v[14];
        }

        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }

        let mix = |v: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, x: u32, y: u32| {
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
            v[d] = (v[d] ^ v[a]).rotate_right(16);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(12);
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
            v[d] = (v[d] ^ v[a]).rotate_right(8);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(7);
        };

        for r in 0..10 {
            let s = SIGMA[r];
            mix(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
            mix(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
            mix(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
            mix(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
            mix(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
            mix(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
            mix(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
            mix(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
        }

        for i in 0..8 {
            h[i] ^= v[i] ^ v[i + 8];
        }
    }

    let mut out = [0u8; 16];
    for i in 0..4 {
        out[i * 4..(i + 1) * 4].copy_from_slice(&h[i].to_le_bytes());
    }
    out
}

fn blake2s_256(data: &[u8]) -> [u8; 32] {
    // Used solely to derive WireGuard mac1_key = BLAKE2s("mac1----" || peer_pub)
    const IV: [u32; 8] = [
        0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
        0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
    ];
    const SIGMA: [[usize; 16]; 10] = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
        [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
        [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
        [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
        [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
        [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
        [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
        [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
        [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    ];

    let mut h = IV;
    h[0] ^= 0x01010020;

    let mut block = [0u8; 64];
    let len = data.len().min(64);
    block[..len].copy_from_slice(&data[..len]);

    let mut v = [0u32; 16];
    v[..8].copy_from_slice(&h);
    v[8..].copy_from_slice(&IV);
    v[12] ^= len as u32;
    v[14] = !v[14];

    let mut m = [0u32; 16];
    for i in 0..16 {
        m[i] = u32::from_le_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    let mix = |v: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, x: u32, y: u32| {
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
        v[d] = (v[d] ^ v[a]).rotate_right(16);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(12);
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
        v[d] = (v[d] ^ v[a]).rotate_right(8);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(7);
    };
    for r in 0..10 {
        let s = SIGMA[r];
        mix(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        mix(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        mix(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        mix(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        mix(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        mix(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        mix(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        mix(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..(i + 1) * 4].copy_from_slice(&h[i].to_le_bytes());
    }
    out
}

fn build_wg_probe_packet(peer_pub_b64: &str, reserved: [u8; 3]) -> [u8; 148] {
    let mut pkt = [0u8; 148];
    pkt[0] = 1; // Type: Handshake Initiation
    pkt[1] = reserved[0];
    pkt[2] = reserved[1];
    pkt[3] = reserved[2];
    // Sender index + ephemeral pub + encrypted static/timestamp filled with random bytes
    OsRng.fill(&mut pkt[4..116]);

    let peer_bytes = STANDARD
        .decode(peer_pub_b64.trim())
        .unwrap_or_else(|_| vec![0u8; 32]);
    let mut mac1_input = Vec::with_capacity(40);
    mac1_input.extend_from_slice(b"mac1----");
    mac1_input.extend_from_slice(&peer_bytes[..peer_bytes.len().min(32)]);
    let mac1_key = blake2s_256(&mac1_input);
    let mac1 = blake2s_128(&mac1_key, &pkt[..116]);
    pkt[116..132].copy_from_slice(&mac1);
    pkt
}

async fn probe_quic_udp(ip: IpAddr, port: u16) -> Option<u64> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let target = SocketAddr::new(ip, port);
    sock.connect(target).await.ok()?;

    // Minimal QUIC Initial-like datagram (version 0x00000001, 1200 bytes) to elicit Retry/VersionNeg/Initial
    let mut pkt = [0u8; 1200];
    pkt[0] = 0xc3;
    pkt[1..5].copy_from_slice(&[0x00, 0x00, 0x00, 0x01]);
    pkt[5] = 8; // DCID len
    OsRng.fill(&mut pkt[6..14]);
    pkt[14] = 8; // SCID len
    OsRng.fill(&mut pkt[15..23]);

    let t0 = Instant::now();
    sock.send(&pkt).await.ok()?;
    let mut buf = [0u8; 2048];
    match tokio::time::timeout(Duration::from_millis(1200), sock.recv(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => Some(t0.elapsed().as_millis().max(1) as u64),
        _ => None,
    }
}

async fn probe_wg_udp(ip: IpAddr, port: u16, peer_pub: &str, reserved: [u8; 3]) -> Option<u64> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let target = SocketAddr::new(ip, port);
    sock.connect(target).await.ok()?;

    let pkt = build_wg_probe_packet(peer_pub, reserved);
    let t0 = Instant::now();
    sock.send(&pkt).await.ok()?;
    let mut buf = [0u8; 256];
    match tokio::time::timeout(Duration::from_millis(1100), sock.recv(&mut buf)).await {
        Ok(Ok(n)) if n >= 32 => Some(t0.elapsed().as_millis().max(1) as u64),
        _ => None,
    }
}

pub async fn scan_warp_endpoints(
    app_data_dir: &Path,
    mode: &str,
) -> Result<Vec<ScannedEndpoint>, String> {
    let state = load_warp_state(app_data_dir);

    if mode == "masque" {
        let masque = state.masque.ok_or_else(|| {
            "Профиль MASQUE ещё не зарегистрирован. Нажмите «Зарегистрировать WARP».".to_string()
        })?;
        let home_ip: IpAddr = masque
            .home_endpoint_ip
            .parse()
            .map_err(|_| format!("Некорректный home-edge IP: {}", masque.home_endpoint_ip))?;

        let ports = [443u16, 500, 1701, 4443, 4500, 8443, 8095];
        let mut handles = Vec::new();
        for port in ports {
            let ip_str = masque.home_endpoint_ip.clone();
            handles.push(tokio::spawn(async move {
                probe_quic_udp(home_ip, port).await.map(|rtt| ScannedEndpoint {
                    endpoint: format!("{}:{}", ip_str, port),
                    ip: ip_str,
                    port,
                    rtt_ms: rtt,
                    transport: "QUIC (home-edge)".to_string(),
                })
            }));
        }

        // Also test HTTP/2 TCP fallback (162.159.198.2:443)
        let h2_handle = tokio::spawn(async move {
            let addr: SocketAddr = format!("{}:{}", MASQUE_H2_FALLBACK_IP, MASQUE_H2_FALLBACK_PORT)
                .parse()
                .ok()?;
            let t0 = Instant::now();
            match tokio::time::timeout(Duration::from_millis(1500), TcpStream::connect(addr)).await
            {
                Ok(Ok(_)) => Some(ScannedEndpoint {
                    endpoint: format!("{}:{}", MASQUE_H2_FALLBACK_IP, MASQUE_H2_FALLBACK_PORT),
                    ip: MASQUE_H2_FALLBACK_IP.to_string(),
                    port: MASQUE_H2_FALLBACK_PORT,
                    rtt_ms: t0.elapsed().as_millis().max(1) as u64,
                    transport: "HTTP/2 (TCP fallback)".to_string(),
                }),
                _ => None,
            }
        });

        let mut results = Vec::new();
        for h in handles {
            if let Ok(Some(item)) = h.await {
                results.push(item);
            }
        }
        if let Ok(Some(h2)) = h2_handle.await {
            results.push(h2);
        }
        results.sort_by_key(|r| r.rtt_ms);
        return Ok(results);
    }

    // WireGuard / AmneziaWG Anycast scan
    let (peer_pub, reserved) = if let Some(wg) = state.wg {
        (wg.peer_public_key, wg.reserved)
    } else {
        (
            "bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=".to_string(),
            [0, 0, 0],
        )
    };

    let ports = [2408u16, 500, 1701, 4500, 2371, 4233, 7152, 8854];
    let mut candidate_ips: Vec<Ipv4Addr> = Vec::new();
    {
        let mut rng = rand::thread_rng();
        // Sample across 162.159.192.0/24, 162.159.193.0/24, 162.159.195.0/24, 188.114.96.0/22
        for third in [192u8, 193, 195] {
            for _ in 0..12 {
                let fourth = rng.gen_range(1..=254);
                candidate_ips.push(Ipv4Addr::new(162, 159, third, fourth));
            }
        }
        for third in [96u8, 97, 98, 99] {
            for _ in 0..10 {
                let fourth = rng.gen_range(1..=254);
                candidate_ips.push(Ipv4Addr::new(188, 114, third, fourth));
            }
        }
    }

    let sem = Arc::new(Semaphore::new(48));
    let mut handles = Vec::new();
    for ip in candidate_ips {
        // Pair each sampled IP with 2 ports from Cloudflare's list to keep scan crisp (< 2s)
        let p1 = ports[(ip.octets()[3] as usize) % ports.len()];
        let p2 = ports[(ip.octets()[3] as usize + 3) % ports.len()];
        for port in [p1, p2] {
            let sem_c = sem.clone();
            let pub_c = peer_pub.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem_c.acquire().await.ok()?;
                probe_wg_udp(IpAddr::V4(ip), port, &pub_c, reserved)
                    .await
                    .map(|rtt| ScannedEndpoint {
                        endpoint: format!("{}:{}", ip, port),
                        ip: ip.to_string(),
                        port,
                        rtt_ms: rtt,
                        transport: "WireGuard/AWG UDP".to_string(),
                    })
            }));
        }
    }

    let mut results = Vec::new();
    for h in handles {
        if let Ok(Some(item)) = h.await {
            results.push(item);
        }
    }
    results.sort_by_key(|r| r.rtt_ms);
    results.truncate(10);
    Ok(results)
}

fn resolve_dns_list(dns_choice: &str, for_masque: bool) -> Result<Vec<String>, String> {
    if for_masque {
        // Keep reliable direct IPs inside type: masque so Smart DNS / DoH URLs never break handshake
        return Ok(vec!["1.1.1.1".to_string(), "8.8.8.8".to_string()]);
    }
    let trimmed = dns_choice.trim();
    if trimmed.is_empty() {
        return Ok(vec!["1.1.1.1".to_string(), "8.8.8.8".to_string()]);
    }
    let normalized = crate::config_gen::normalize_dns_entry(trimmed)?;
    Ok(vec![normalized])
}

fn resolve_endpoint(
    settings: &WarpConstructorSettings,
    default_ip: &str,
    default_port: u16,
) -> (String, u16) {
    match settings.endpoint_mode.as_str() {
        "auto" if !settings.scanned_endpoint.trim().is_empty() => {
            strip_port_zero(&settings.scanned_endpoint, default_port)
        }
        "custom" if !settings.custom_endpoint.trim().is_empty() => {
            strip_port_zero(&settings.custom_endpoint, default_port)
        }
        _ => (default_ip.to_string(), default_port),
    }
}

pub struct WarpMihomoBundle {
    pub proxies: Vec<(String, JsonValue)>,
    pub has_fallback_group: bool,
    pub primary_target: String,
}

fn build_masque_proxy_entry(
    m: &WarpMasqueProfile,
    settings: &WarpConstructorSettings,
    dns_list: Vec<JsonValue>,
    dialer: Option<&str>,
    use_h2: bool,
    explicit_name: &str,
) -> (String, JsonValue) {
    let (server, port) = if use_h2 {
        let trimmed_scanned = settings.scanned_endpoint.trim();
        if settings.endpoint_mode == "custom" && !settings.custom_endpoint.trim().is_empty() {
            resolve_endpoint(settings, MASQUE_H2_FALLBACK_IP, MASQUE_H2_FALLBACK_PORT)
        } else if settings.endpoint_mode == "auto" && trimmed_scanned.ends_with(":443") {
            resolve_endpoint(settings, MASQUE_H2_FALLBACK_IP, MASQUE_H2_FALLBACK_PORT)
        } else {
            (MASQUE_H2_FALLBACK_IP.to_string(), MASQUE_H2_FALLBACK_PORT)
        }
    } else {
        resolve_endpoint(settings, &m.home_endpoint_ip, m.home_endpoint_port)
    };

    let name = explicit_name.to_string();
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(name.clone()));
    obj.insert("type".into(), JsonValue::String("masque".into()));
    obj.insert("server".into(), JsonValue::String(server));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert(
        "private-key".into(),
        JsonValue::String(m.private_key_sec1_b64.clone()),
    );
    obj.insert(
        "public-key".into(),
        JsonValue::String(m.peer_public_key_b64.clone()),
    );
    obj.insert("ip".into(), JsonValue::String(format!("{}/32", m.address_v4)));
    obj.insert(
        "ipv6".into(),
        JsonValue::String(format!("{}/128", m.address_v6)),
    );
    obj.insert("sni".into(), JsonValue::String(MASQUE_SNI.to_string()));
    obj.insert("mtu".into(), JsonValue::Number(1280.into()));
    obj.insert("udp".into(), JsonValue::Bool(true));
    obj.insert(
        "network".into(),
        JsonValue::String(if use_h2 { "h2" } else { "quic" }.to_string()),
    );
    obj.insert("remote-dns-resolve".into(), JsonValue::Bool(true));
    obj.insert("dns".into(), JsonValue::Array(dns_list));
    if let Some(dp) = dialer {
        obj.insert("dialer-proxy".into(), JsonValue::String(dp.to_string()));
    }
    (name, JsonValue::Object(obj))
}

fn build_wg_or_awg_proxy_entry(
    wg: &WarpWgProfile,
    settings: &WarpConstructorSettings,
    dns_list: Vec<JsonValue>,
    dialer: Option<&str>,
) -> (String, JsonValue) {
    let (server, port) = resolve_endpoint(settings, &wg.endpoint_ip, wg.endpoint_port);

    let name = match settings.preset.as_str() {
        "awg_cps" => "WARP AmneziaWG (CPS I1)".to_string(),
        "awg_junk" => "WARP AmneziaWG (Junk)".to_string(),
        _ => "WARP WireGuard".to_string(),
    };

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(name.clone()));
    obj.insert("type".into(), JsonValue::String("wireguard".into()));
    obj.insert("server".into(), JsonValue::String(server));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("private-key".into(), JsonValue::String(wg.private_key.clone()));
    obj.insert(
        "public-key".into(),
        JsonValue::String(wg.peer_public_key.clone()),
    );
    obj.insert(
        "ip".into(),
        JsonValue::String(format!("{}/32", wg.address_v4)),
    );
    obj.insert(
        "ipv6".into(),
        JsonValue::String(format!("{}/128", wg.address_v6)),
    );
    obj.insert(
        "reserved".into(),
        JsonValue::Array(wg.reserved.iter().map(|b| JsonValue::Number((*b).into())).collect()),
    );
    obj.insert("mtu".into(), JsonValue::Number(1280.into()));
    obj.insert("udp".into(), JsonValue::Bool(true));
    obj.insert("remote-dns-resolve".into(), JsonValue::Bool(true));
    obj.insert("dns".into(), JsonValue::Array(dns_list));
    if let Some(dp) = dialer {
        obj.insert("dialer-proxy".into(), JsonValue::String(dp.to_string()));
    }

    if settings.preset == "awg_cps" || settings.preset == "awg_junk" {
        let mut awg = serde_json::Map::new();
        // Critical WARP-compatible header & padding parameters
        awg.insert("s1".into(), JsonValue::Number(0.into()));
        awg.insert("s2".into(), JsonValue::Number(0.into()));
        awg.insert("s3".into(), JsonValue::Number(0.into()));
        awg.insert("s4".into(), JsonValue::Number(0.into()));
        awg.insert("h1".into(), JsonValue::Number(1.into()));
        awg.insert("h2".into(), JsonValue::Number(2.into()));
        awg.insert("h3".into(), JsonValue::Number(3.into()));
        awg.insert("h4".into(), JsonValue::Number(4.into()));

        if settings.preset == "awg_cps" {
            awg.insert("jc".into(), JsonValue::Number(4.into()));
            awg.insert("jmin".into(), JsonValue::Number(40.into()));
            awg.insert("jmax".into(), JsonValue::Number(70.into()));
            awg.insert("i1".into(), JsonValue::String(WARP_CPS_I1.to_string()));
        } else {
            awg.insert("jc".into(), JsonValue::Number(120.into()));
            awg.insert("jmin".into(), JsonValue::Number(23.into()));
            awg.insert("jmax".into(), JsonValue::Number(911.into()));
        }
        obj.insert("amnezia-wg-option".into(), JsonValue::Object(awg));
    }

    (name, JsonValue::Object(obj))
}

pub fn build_warp_mihomo_proxies(
    state: &WarpStateStore,
    settings: &WarpConstructorSettings,
) -> Result<WarpMihomoBundle, String> {
    let is_wg_preset = !matches!(settings.preset.as_str(), "masque_quic" | "masque_h2");
    let dialer = if settings.endpoint_mode == "relay" && !settings.dialer_proxy.trim().is_empty() {
        Some(settings.dialer_proxy.trim().to_string())
    } else {
        None
    };

    let mut proxies: Vec<(String, JsonValue)> = Vec::new();
    let mut wg_primary: Option<String> = None;

    if is_wg_preset {
        let wg = state.wg.as_ref().ok_or_else(|| {
            "Профиль WARP WireGuard/AWG ещё не зарегистрирован. Нажмите «Зарегистрировать WARP»."
                .to_string()
        })?;
        let wg_dns: Vec<JsonValue> = resolve_dns_list(&settings.dns, false)?
            .into_iter()
            .map(JsonValue::String)
            .collect();
        let (wg_name, wg_val) =
            build_wg_or_awg_proxy_entry(wg, settings, wg_dns, dialer.as_deref());
        wg_primary = Some(wg_name.clone());
        proxies.push((wg_name, wg_val));
    }

    let mut has_fallback_group = false;
    if let Some(m) = state.masque.as_ref() {
        let masque_dns: Vec<JsonValue> = resolve_dns_list(&settings.dns, true)?
            .into_iter()
            .map(JsonValue::String)
            .collect();
        proxies.push(build_masque_proxy_entry(
            m,
            settings,
            masque_dns.clone(),
            dialer.as_deref(),
            true,
            "WARP-H2",
        ));
        proxies.push(build_masque_proxy_entry(
            m,
            settings,
            masque_dns,
            dialer.as_deref(),
            false,
            "WARP-QUIC",
        ));
        has_fallback_group = true;
    } else if !is_wg_preset {
        return Err(
            "Профиль WARP MASQUE ещё не зарегистрирован. Нажмите «Зарегистрировать WARP»."
                .to_string(),
        );
    }

    let primary_target = wg_primary.unwrap_or_else(|| "WARP".to_string());
    Ok(WarpMihomoBundle {
        proxies,
        has_fallback_group,
        primary_target,
    })
}

pub fn build_warp_mihomo_proxy(
    state: &WarpStateStore,
    settings: &WarpConstructorSettings,
) -> Result<(String, JsonValue), String> {
    let is_masque = settings.preset == "masque_quic" || settings.preset == "masque_h2";
    let dns_list: Vec<JsonValue> = resolve_dns_list(&settings.dns, is_masque)?
        .into_iter()
        .map(JsonValue::String)
        .collect();

    let dialer = if settings.endpoint_mode == "relay" && !settings.dialer_proxy.trim().is_empty() {
        Some(settings.dialer_proxy.trim().to_string())
    } else {
        None
    };

    match settings.preset.as_str() {
        "masque_quic" | "masque_h2" => {
            let m = state.masque.as_ref().ok_or_else(|| {
                "Профиль WARP MASQUE ещё не зарегистрирован. Нажмите «Зарегистрировать WARP»."
                    .to_string()
            })?;
            let is_h2 = settings.preset == "masque_h2";
            let label = if is_h2 { "WARP-H2" } else { "WARP-QUIC" };
            Ok(build_masque_proxy_entry(
                m,
                settings,
                dns_list,
                dialer.as_deref(),
                is_h2,
                label,
            ))
        }
        _ => {
            let wg = state.wg.as_ref().ok_or_else(|| {
                "Профиль WARP WireGuard/AWG ещё не зарегистрирован. Нажмите «Зарегистрировать WARP»."
                    .to_string()
            })?;
            Ok(build_wg_or_awg_proxy_entry(
                wg,
                settings,
                dns_list,
                dialer.as_deref(),
            ))
        }
    }
}

pub fn export_warp_configs(
    app_data_dir: &Path,
    settings: &WarpConstructorSettings,
) -> Result<WarpExportBundle, String> {
    let state = load_warp_state(app_data_dir);
    let wg = state.wg.as_ref().ok_or_else(|| {
        "Нет сохранённых ключей WARP. Сначала выполните регистрацию.".to_string()
    })?;

    let (awg_ip, awg_port) = resolve_endpoint(settings, &wg.endpoint_ip, wg.endpoint_port);
    let trimmed_dns = settings.dns.trim();
    let dns_str = if trimmed_dns.parse::<std::net::Ipv4Addr>().is_ok() {
        trimmed_dns.to_string()
    } else if trimmed_dns.contains("dns.google") || trimmed_dns == "8.8.8.8" {
        "8.8.8.8, 8.8.4.4".to_string()
    } else if trimmed_dns.contains("quad9") || trimmed_dns == "9.9.9.9" {
        "9.9.9.9".to_string()
    } else {
        "1.1.1.1, 8.8.8.8".to_string()
    };

    let (jc, jmin, jmax, i1_line) = if settings.preset == "awg_junk" {
        (120, 23, 911, String::new())
    } else {
        (4, 40, 70, format!("I1 = {}\n", WARP_CPS_I1))
    };

    let awg_section = if settings.preset == "wireguard" {
        String::new()
    } else {
        format!(
            "Jc = {jc}\nJmin = {jmin}\nJmax = {jmax}\nS1 = 0\nS2 = 0\nS3 = 0\nS4 = 0\nH1 = 1\nH2 = 2\nH3 = 3\nH4 = 4\n{i1_line}"
        )
    };

    let awg_conf = format!(
        "[Interface]\nPrivateKey = {priv_key}\nAddress = {v4}/32, {v6}/128\nDNS = {dns_str}\nMTU = 1280\n{awg_section}\n[Peer]\nPublicKey = {pub_key}\nAllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = {awg_ip}:{awg_port}\n",
        priv_key = wg.private_key,
        v4 = wg.address_v4,
        v6 = wg.address_v6,
        pub_key = wg.peer_public_key,
    );

    let (_, proxy_json) = build_warp_mihomo_proxy(&state, settings)?;
    let proxy_yaml = serde_yaml::to_string(&json!({ "proxies": [proxy_json] }))
        .unwrap_or_default();

    let xray_json = serde_json::to_string_pretty(&json!({
        "outbounds": [{
            "tag": "warp-out",
            "protocol": "wireguard",
            "settings": {
                "secretKey": wg.private_key,
                "address": [format!("{}/32", wg.address_v4), format!("{}/128", wg.address_v6)],
                "peers": [{
                    "publicKey": wg.peer_public_key,
                    "endpoint": format!("{}:{}", awg_ip, awg_port)
                }],
                "reserved": wg.reserved,
                "mtu": 1280
            }
        }]
    }))
    .unwrap_or_default();

    Ok(WarpExportBundle {
        awg_conf,
        clash_yaml: proxy_yaml,
        xray_json,
    })
}
