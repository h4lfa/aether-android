use base64::engine::general_purpose::{
    STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD,
};
use base64::Engine;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use serde_yaml::Value as YamlValue;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOptions {
    pub send_hwid: bool,
    pub hwid: Option<String>,
    #[serde(
        default,
        alias = "userAgent",
        alias = "user_agent",
        alias = "uaMode",
        alias = "ua_mode",
        alias = "user_agent_mode"
    )]
    pub user_agent_mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionMeta {
    pub title: String,
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
    pub update_interval_hours: Option<u64>,
    pub update_always: bool,
    pub support_url: Option<String>,
    pub announce: Option<String>,
    pub announce_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedProxy {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub server: String,
    pub port: u16,
    pub description: Option<String>,
    pub delay_ms: Option<u64>,
    /// Full mihomo proxy object serialized as JSON value (convertible losslessly to YAML).
    pub mihomo_config: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionProfile {
    pub id: String,
    pub source: String,
    pub is_url: bool,
    pub meta: SubscriptionMeta,
    pub proxies: Vec<ImportedProxy>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesStore {
    pub profiles: Vec<SubscriptionProfile>,
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn get_or_create_hwid(app_data_dir: &Path) -> String {
    let path = app_data_dir.join("device_id.txt");
    if let Ok(existing) = fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let _ = fs::create_dir_all(app_data_dir);
    let id = uuid::Uuid::new_v4().to_string();
    let _ = fs::write(&path, &id);
    id
}

pub fn load_profiles(app_data_dir: &Path) -> ProfilesStore {
    let path = app_data_dir.join("profiles.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<ProfilesStore>(&raw) {
            return parsed;
        }
    }
    ProfilesStore::default()
}

pub fn save_profiles(app_data_dir: &Path, store: &ProfilesStore) -> Result<(), String> {
    fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Не удалось создать каталог данных: {}", e))?;
    let path = app_data_dir.join("profiles.json");
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| format!("Ошибка сериализации профилей: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Ошибка сохранения profiles.json: {}", e))
}

fn decode_base64_flex(input: &str) -> Option<Vec<u8>> {
    let cleaned: String = input
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    for engine in [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD] {
        if let Ok(bytes) = engine.decode(&cleaned) {
            return Some(bytes);
        }
    }
    None
}

fn decode_base64_utf8(input: &str) -> Option<String> {
    let bytes = decode_base64_flex(input)?;
    String::from_utf8(bytes).ok()
}

fn decode_maybe_base64_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("base64:") {
        if let Some(decoded) = decode_base64_utf8(rest) {
            return decoded.trim().to_string();
        }
    }
    percent_decode_str(trimmed).decode_utf8_lossy().trim().to_string()
}

const ENCRYPTED_MSG: &str = "Ссылка зашифрована закрытым ключом Happ/v2RayTun. Скопируйте у провайдера обычную HTTPS-подписку, Clash YAML или прямой ключ vless://";

pub fn unwrap_deeplink(raw: &str) -> Result<String, String> {
    let mut current = raw.trim().to_string();
    for _ in 0..4 {
        let lower = current.to_ascii_lowercase();
        if lower.starts_with("happ://crypt") || lower.starts_with("v2raytun://crypt") {
            return Err(ENCRYPTED_MSG.to_string());
        }

        if let Some(rest) = strip_prefix_ci(&current, "aether://import/")
            .or_else(|| strip_prefix_ci(&current, "v2raytun://import/"))
            .or_else(|| strip_prefix_ci(&current, "v2raytun://add/"))
            .or_else(|| strip_prefix_ci(&current, "happ://add/"))
            .or_else(|| strip_prefix_ci(&current, "happ://import/"))
            .or_else(|| strip_prefix_ci(&current, "flclash://import/"))
            .or_else(|| strip_prefix_ci(&current, "flclash://add/"))
        {
            current = percent_decode_str(rest).decode_utf8_lossy().trim().to_string();
            continue;
        }

        if lower.starts_with("clash://install-config")
            || lower.starts_with("flclash://install-config")
            || lower.starts_with("aether://install-config")
        {
            if let Ok(u) = Url::parse(&current) {
                if let Some((_, val)) = u.query_pairs().find(|(k, _)| k == "url") {
                    current = val.trim().to_string();
                    continue;
                }
            }
        }
        break;
    }
    Ok(current)
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn is_junk_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    matches!(
        h.as_str(),
        "" | "127.0.0.1" | "0.0.0.0" | "localhost" | "1.1.1.1" | "8.8.8.8" | "::1"
    )
}

fn is_junk_banner_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let patterns = [
        "更新",
        "官网",
        "订阅",
        "剩余",
        "流量",
        "到期",
        "重置",
        "网址",
        "expire",
        "traffic",
        "telegram",
        "t.me/",
    ];
    patterns.iter().any(|p| lower.contains(p))
}

fn parse_userinfo(val: &str, meta: &mut SubscriptionMeta) {
    for part in val.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let k = kv.next().unwrap_or("").trim().to_ascii_lowercase();
        let v = kv.next().unwrap_or("").trim().parse::<u64>().ok();
        match (k.as_str(), v) {
            ("upload", Some(n)) => meta.upload = Some(n),
            ("download", Some(n)) => meta.download = Some(n),
            ("total", Some(n)) => meta.total = Some(n),
            ("expire", Some(n)) => meta.expire = Some(n),
            _ => {}
        }
    }
}

fn parse_meta_kv(key: &str, val: &str, meta: &mut SubscriptionMeta) {
    let k = key.trim().to_ascii_lowercase();
    let v = val.trim();
    match k.as_str() {
        "profile-title" | "x-profile-title" => {
            let decoded = decode_maybe_base64_tag(v);
            if !decoded.is_empty() {
                meta.title = decoded;
            }
        }
        "subscription-userinfo" => parse_userinfo(v, meta),
        "profile-update-interval" => {
            if let Ok(h) = v.parse::<u64>() {
                meta.update_interval_hours = Some(h);
            }
        }
        "update-always" => {
            meta.update_always = matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
        }
        "support-url" | "profile-web-page-url" => {
            if !v.is_empty() {
                meta.support_url = Some(v.to_string());
            }
        }
        "announce" => {
            let decoded = decode_maybe_base64_tag(v);
            if !decoded.is_empty() {
                // Extract optional #RRGGBB color prefix/tag if present
                let mut color = None;
                let mut text = decoded.clone();
                if let Some(idx) = decoded.find('#') {
                    let candidate = &decoded[idx..];
                    if candidate.len() >= 7
                        && candidate[1..7].chars().all(|c| c.is_ascii_hexdigit())
                    {
                        color = Some(candidate[..7].to_string());
                        text = format!(
                            "{}{}",
                            decoded[..idx].trim(),
                            decoded[idx + 7..].trim()
                        )
                        .trim()
                        .to_string();
                    }
                }
                meta.announce = Some(if text.is_empty() { decoded } else { text });
                if color.is_some() {
                    meta.announce_color = color;
                }
            }
        }
        _ => {}
    }
}

/// Отделяет ведущие строки с `#`, `//` и пустые строки, парсит метаданные
/// (`#profile-title:`, `#subscription-userinfo:`, `#announce:` и др.) и возвращает очищенное тело.
fn strip_leading_hash_metadata(raw: &str, meta: &mut SubscriptionMeta) -> String {
    let no_bom = raw.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = no_bom.lines().collect();
    let mut idx = 0usize;

    while idx < lines.len() {
        let trimmed = lines[idx].trim();
        if trimmed.is_empty() {
            idx += 1;
            continue;
        }
        if trimmed.starts_with('#') {
            let body = trimmed.trim_start_matches('#').trim();
            if let Some((k, v)) = body.split_once(':') {
                parse_meta_kv(k, v, meta);
            } else if let Some((k, v)) = body.split_once('=') {
                parse_meta_kv(k, v, meta);
            }
            idx += 1;
            continue;
        }
        if trimmed.starts_with("//") {
            idx += 1;
            continue;
        }
        break;
    }

    lines[idx..].join("\n")
}

fn split_fragment_and_description(fragment: &str) -> (String, Option<String>) {
    let decoded_frag = percent_decode_str(fragment).decode_utf8_lossy().to_string();
    if let Some((title, query)) = decoded_frag.split_once('?') {
        let mut desc = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k.eq_ignore_ascii_case("serverDescription") {
                    let d = decode_base64_utf8(v)
                        .unwrap_or_else(|| percent_decode_str(v).decode_utf8_lossy().to_string());
                    if !d.trim().is_empty() {
                        desc = Some(d.trim().to_string());
                    }
                }
            }
        }
        (title.trim().to_string(), desc)
    } else {
        (decoded_frag.trim().to_string(), None)
    }
}

fn query_map(url: &Url) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for (k, v) in url.query_pairs() {
        map.insert(k.to_ascii_lowercase(), v.to_string());
    }
    map
}

fn is_truthy(val: Option<&String>) -> bool {
    matches!(
        val.map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true") | Some("yes")
    )
}

fn make_imported(
    name: String,
    protocol: &str,
    server: String,
    port: u16,
    description: Option<String>,
    mihomo_config: JsonValue,
) -> Option<ImportedProxy> {
    if is_junk_host(&server) || port == 0 || is_junk_banner_name(&name) {
        return None;
    }
    let final_name = if name.trim().is_empty() {
        format!("{} ({}:{})", protocol.to_uppercase(), server, port)
    } else {
        name.trim().to_string()
    };
    Some(ImportedProxy {
        id: uuid::Uuid::new_v4().simple().to_string(),
        name: final_name,
        protocol: protocol.to_string(),
        server,
        port,
        description,
        delay_ms: None,
        mihomo_config,
    })
}

fn parse_vless_uri(raw: &str) -> Option<ImportedProxy> {
    let url = Url::parse(raw).ok()?;
    let uuid = url.username().to_string();
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(443);
    let q = query_map(&url);
    let (frag_name, desc) = split_fragment_and_description(url.fragment().unwrap_or(""));

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("vless".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("uuid".into(), JsonValue::String(uuid));
    obj.insert("udp".into(), JsonValue::Bool(true));
    obj.insert("packet-encoding".into(), JsonValue::String("xudp".into()));

    if let Some(flow) = q.get("flow").filter(|s| !s.is_empty()) {
        obj.insert("flow".into(), JsonValue::String(flow.clone()));
    }
    if let Some(enc) = q.get("encryption").filter(|s| !s.is_empty() && *s != "none") {
        obj.insert("encryption".into(), JsonValue::String(enc.clone()));
    }

    let security = q
        .get("security")
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if security == "tls" || security == "reality" {
        obj.insert("tls".into(), JsonValue::Bool(true));
    }
    if let Some(sni) = q.get("sni").filter(|s| !s.is_empty()) {
        obj.insert("servername".into(), JsonValue::String(sni.clone()));
    }
    if let Some(fp) = q.get("fp").filter(|s| !s.is_empty()) {
        obj.insert("client-fingerprint".into(), JsonValue::String(fp.clone()));
    }
    if is_truthy(q.get("allowinsecure")) || is_truthy(q.get("insecure")) {
        obj.insert("skip-cert-verify".into(), JsonValue::Bool(true));
    }
    if let Some(alpn) = q.get("alpn").filter(|s| !s.is_empty()) {
        let list: Vec<JsonValue> = alpn
            .split(',')
            .map(|a| JsonValue::String(a.trim().to_string()))
            .collect();
        obj.insert("alpn".into(), JsonValue::Array(list));
    }

    if security == "reality" {
        let mut ropts = serde_json::Map::new();
        if let Some(pbk) = q.get("pbk").filter(|s| !s.is_empty()) {
            ropts.insert("public-key".into(), JsonValue::String(pbk.clone()));
        }
        if let Some(sid) = q.get("sid") {
            ropts.insert("short-id".into(), JsonValue::String(sid.clone()));
        }
        obj.insert("reality-opts".into(), JsonValue::Object(ropts));
    }

    let network = q
        .get("type")
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "tcp".to_string());
    obj.insert("network".into(), JsonValue::String(network.clone()));

    match network.as_str() {
        "ws" => {
            let mut ws = serde_json::Map::new();
            if let Some(p) = q.get("path") {
                ws.insert("path".into(), JsonValue::String(p.clone()));
            }
            if let Some(h) = q.get("host").filter(|s| !s.is_empty()) {
                let mut headers = serde_json::Map::new();
                headers.insert("Host".into(), JsonValue::String(h.clone()));
                ws.insert("headers".into(), JsonValue::Object(headers));
            }
            obj.insert("ws-opts".into(), JsonValue::Object(ws));
        }
        "grpc" => {
            let mut grpc = serde_json::Map::new();
            if let Some(sn) = q.get("servicename").filter(|s| !s.is_empty()) {
                grpc.insert("grpc-service-name".into(), JsonValue::String(sn.clone()));
            }
            obj.insert("grpc-opts".into(), JsonValue::Object(grpc));
        }
        "h2" => {
            let mut h2 = serde_json::Map::new();
            if let Some(p) = q.get("path") {
                h2.insert("path".into(), JsonValue::String(p.clone()));
            }
            if let Some(h) = q.get("host").filter(|s| !s.is_empty()) {
                h2.insert(
                    "host".into(),
                    JsonValue::Array(vec![JsonValue::String(h.clone())]),
                );
            }
            obj.insert("h2-opts".into(), JsonValue::Object(h2));
        }
        "xhttp" | "splithttp" => {
            obj.insert("network".into(), JsonValue::String("xhttp".into()));
            let mut xh = serde_json::Map::new();
            if let Some(p) = q.get("path") {
                xh.insert("path".into(), JsonValue::String(p.clone()));
            }
            if let Some(h) = q.get("host").filter(|s| !s.is_empty()) {
                xh.insert("host".into(), JsonValue::String(h.clone()));
            }
            if let Some(m) = q.get("mode").filter(|s| !s.is_empty()) {
                xh.insert("mode".into(), JsonValue::String(m.clone()));
            }
            obj.insert("xhttp-opts".into(), JsonValue::Object(xh));
        }
        _ => {}
    }

    make_imported(frag_name, "vless", server, port, desc, JsonValue::Object(obj))
}

fn parse_vmess_uri(raw: &str) -> Option<ImportedProxy> {
    let rest = strip_prefix_ci(raw, "vmess://")?;
    if let Some(decoded) = decode_base64_utf8(rest) {
        if let Ok(v) = serde_json::from_str::<JsonValue>(&decoded) {
            let server = v.get("add")?.as_str()?.to_string();
            let port = v
                .get("port")
                .and_then(|p| p.as_u64().or_else(|| p.as_str()?.parse().ok()))?
                as u16;
            let uuid = v.get("id")?.as_str()?.to_string();
            let alter_id = v
                .get("aid")
                .and_then(|a| a.as_u64().or_else(|| a.as_str()?.parse().ok()))
                .unwrap_or(0);
            let name = v
                .get("ps")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            let cipher = v
                .get("scy")
                .and_then(|s| s.as_str())
                .unwrap_or("auto")
                .to_string();
            let net = v
                .get("net")
                .and_then(|s| s.as_str())
                .unwrap_or("tcp")
                .to_ascii_lowercase();
            let tls_on = v
                .get("tls")
                .and_then(|s| s.as_str())
                .map(|s| s.eq_ignore_ascii_case("tls"))
                .unwrap_or(false);

            let mut obj = serde_json::Map::new();
            obj.insert("name".into(), JsonValue::String(name.clone()));
            obj.insert("type".into(), JsonValue::String("vmess".into()));
            obj.insert("server".into(), JsonValue::String(server.clone()));
            obj.insert("port".into(), JsonValue::Number(port.into()));
            obj.insert("uuid".into(), JsonValue::String(uuid));
            obj.insert("alterId".into(), JsonValue::Number(alter_id.into()));
            obj.insert("cipher".into(), JsonValue::String(cipher));
            obj.insert("udp".into(), JsonValue::Bool(true));
            obj.insert("network".into(), JsonValue::String(net.clone()));
            if tls_on {
                obj.insert("tls".into(), JsonValue::Bool(true));
            }
            if let Some(sni) = v.get("sni").and_then(|s| s.as_str()).filter(|s| !s.is_empty()) {
                obj.insert("servername".into(), JsonValue::String(sni.to_string()));
            }
            if let Some(fp) = v.get("fp").and_then(|s| s.as_str()).filter(|s| !s.is_empty()) {
                obj.insert(
                    "client-fingerprint".into(),
                    JsonValue::String(fp.to_string()),
                );
            }
            if net == "ws" {
                let mut ws = serde_json::Map::new();
                if let Some(path) = v.get("path").and_then(|s| s.as_str()) {
                    ws.insert("path".into(), JsonValue::String(path.to_string()));
                }
                if let Some(host) = v.get("host").and_then(|s| s.as_str()).filter(|s| !s.is_empty()) {
                    let mut h = serde_json::Map::new();
                    h.insert("Host".into(), JsonValue::String(host.to_string()));
                    ws.insert("headers".into(), JsonValue::Object(h));
                }
                obj.insert("ws-opts".into(), JsonValue::Object(ws));
            } else if net == "grpc" {
                let mut grpc = serde_json::Map::new();
                if let Some(path) = v.get("path").and_then(|s| s.as_str()) {
                    grpc.insert("grpc-service-name".into(), JsonValue::String(path.to_string()));
                }
                obj.insert("grpc-opts".into(), JsonValue::Object(grpc));
            }
            return make_imported(name, "vmess", server, port, None, JsonValue::Object(obj));
        }
    }

    // Fallback URI format vmess://uuid@host:port?...#name
    let url = Url::parse(raw).ok()?;
    let uuid = url.username().to_string();
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(443);
    let q = query_map(&url);
    let (frag_name, desc) = split_fragment_and_description(url.fragment().unwrap_or(""));
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("vmess".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("uuid".into(), JsonValue::String(uuid));
    obj.insert("alterId".into(), JsonValue::Number(0.into()));
    obj.insert("cipher".into(), JsonValue::String("auto".into()));
    obj.insert("udp".into(), JsonValue::Bool(true));
    if q.get("security").map(|s| s.as_str()) == Some("tls") {
        obj.insert("tls".into(), JsonValue::Bool(true));
    }
    make_imported(frag_name, "vmess", server, port, desc, JsonValue::Object(obj))
}

fn parse_trojan_uri(raw: &str) -> Option<ImportedProxy> {
    let url = Url::parse(raw).ok()?;
    let password = percent_decode_str(url.username())
        .decode_utf8_lossy()
        .to_string();
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(443);
    let q = query_map(&url);
    let (frag_name, desc) = split_fragment_and_description(url.fragment().unwrap_or(""));

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("trojan".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("password".into(), JsonValue::String(password));
    obj.insert("udp".into(), JsonValue::Bool(true));

    if let Some(sni) = q.get("sni").filter(|s| !s.is_empty()) {
        obj.insert("sni".into(), JsonValue::String(sni.clone()));
    }
    if let Some(fp) = q.get("fp").filter(|s| !s.is_empty()) {
        obj.insert("client-fingerprint".into(), JsonValue::String(fp.clone()));
    }
    if is_truthy(q.get("allowinsecure")) || is_truthy(q.get("insecure")) {
        obj.insert("skip-cert-verify".into(), JsonValue::Bool(true));
    }
    if let Some(net) = q.get("type").filter(|s| !s.is_empty()) {
        let nl = net.to_ascii_lowercase();
        obj.insert("network".into(), JsonValue::String(nl.clone()));
        if nl == "ws" {
            let mut ws = serde_json::Map::new();
            if let Some(p) = q.get("path") {
                ws.insert("path".into(), JsonValue::String(p.clone()));
            }
            if let Some(h) = q.get("host") {
                let mut hdr = serde_json::Map::new();
                hdr.insert("Host".into(), JsonValue::String(h.clone()));
                ws.insert("headers".into(), JsonValue::Object(hdr));
            }
            obj.insert("ws-opts".into(), JsonValue::Object(ws));
        } else if nl == "grpc" {
            let mut grpc = serde_json::Map::new();
            if let Some(sn) = q.get("servicename") {
                grpc.insert("grpc-service-name".into(), JsonValue::String(sn.clone()));
            }
            obj.insert("grpc-opts".into(), JsonValue::Object(grpc));
        }
    }

    make_imported(frag_name, "trojan", server, port, desc, JsonValue::Object(obj))
}

fn parse_ss_uri(raw: &str) -> Option<ImportedProxy> {
    let rest = strip_prefix_ci(raw, "ss://")?;
    let (main_part, frag_part) = match rest.split_once('#') {
        Some((a, b)) => (a, b),
        None => (rest, ""),
    };
    let (frag_name, desc) = split_fragment_and_description(frag_part);

    let (before_query, query_str) = match main_part.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (main_part, None),
    };

    let (cipher, password, server, port) = if let Some((userinfo, hostport)) = before_query.split_once('@') {
        let decoded_userinfo = decode_base64_utf8(userinfo)
            .unwrap_or_else(|| percent_decode_str(userinfo).decode_utf8_lossy().to_string());
        let (c, p) = decoded_userinfo.split_once(':')?;
        let dummy = Url::parse(&format!("http://{}", hostport)).ok()?;
        let srv = dummy.host_str()?.to_string();
        let prt = dummy.port().unwrap_or(8388);
        (c.to_string(), p.to_string(), srv, prt)
    } else {
        let decoded = decode_base64_utf8(before_query)?;
        let (userinfo, hostport) = decoded.split_once('@')?;
        let (c, p) = userinfo.split_once(':')?;
        let dummy = Url::parse(&format!("http://{}", hostport)).ok()?;
        let srv = dummy.host_str()?.to_string();
        let prt = dummy.port().unwrap_or(8388);
        (c.to_string(), p.to_string(), srv, prt)
    };

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("ss".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("cipher".into(), JsonValue::String(cipher));
    obj.insert("password".into(), JsonValue::String(password));
    obj.insert("udp".into(), JsonValue::Bool(true));

    if let Some(qs) = query_str {
        if let Ok(dummy) = Url::parse(&format!("http://localhost/?{}", qs)) {
            let q = query_map(&dummy);
            if let Some(plugin) = q.get("plugin").filter(|s| !s.is_empty()) {
                let mut parts = plugin.split(';');
                if let Some(pname) = parts.next() {
                    obj.insert("plugin".into(), JsonValue::String(pname.to_string()));
                    let mut opts = serde_json::Map::new();
                    for item in parts {
                        if let Some((k, v)) = item.split_once('=') {
                            opts.insert(k.to_string(), JsonValue::String(v.to_string()));
                        }
                    }
                    if !opts.is_empty() {
                        obj.insert("plugin-opts".into(), JsonValue::Object(opts));
                    }
                }
            }
        }
    }

    make_imported(frag_name, "ss", server, port, desc, JsonValue::Object(obj))
}

fn parse_hysteria2_uri(raw: &str) -> Option<ImportedProxy> {
    let normalized = if let Some(r) = strip_prefix_ci(raw, "hy2://") {
        format!("https://{}", r)
    } else if let Some(r) = strip_prefix_ci(raw, "hysteria2://") {
        format!("https://{}", r)
    } else {
        return None;
    };

    let url = Url::parse(&normalized).ok()?;
    let password = percent_decode_str(url.username())
        .decode_utf8_lossy()
        .to_string();
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(443);
    let q = query_map(&url);
    let (frag_name, desc) = split_fragment_and_description(url.fragment().unwrap_or(""));

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("hysteria2".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("password".into(), JsonValue::String(password));

    if let Some(ports) = q.get("mport").or_else(|| q.get("ports")).filter(|s| !s.is_empty()) {
        obj.insert("ports".into(), JsonValue::String(ports.clone()));
    }
    if let Some(hop) = q
        .get("mporthopint")
        .or_else(|| q.get("hop-interval"))
        .and_then(|s| s.parse::<u64>().ok())
    {
        obj.insert("hop-interval".into(), JsonValue::Number(hop.into()));
    }
    if let Some(obfs) = q.get("obfs").filter(|s| !s.is_empty()) {
        obj.insert("obfs".into(), JsonValue::String(obfs.clone()));
    }
    if let Some(opw) = q.get("obfs-password").filter(|s| !s.is_empty()) {
        obj.insert("obfs-password".into(), JsonValue::String(opw.clone()));
    }
    if let Some(sni) = q.get("sni").filter(|s| !s.is_empty()) {
        obj.insert("sni".into(), JsonValue::String(sni.clone()));
    }
    if is_truthy(q.get("insecure")) || is_truthy(q.get("allowinsecure")) {
        obj.insert("skip-cert-verify".into(), JsonValue::Bool(true));
    }
    if let Some(alpn) = q.get("alpn").filter(|s| !s.is_empty()) {
        let list: Vec<JsonValue> = alpn
            .split(',')
            .map(|a| JsonValue::String(a.trim().to_string()))
            .collect();
        obj.insert("alpn".into(), JsonValue::Array(list));
    }

    make_imported(
        frag_name,
        "hysteria2",
        server,
        port,
        desc,
        JsonValue::Object(obj),
    )
}

fn parse_tuic_uri(raw: &str) -> Option<ImportedProxy> {
    let rest = strip_prefix_ci(raw, "tuic://")?;
    let url = Url::parse(&format!("https://{}", rest)).ok()?;
    let uuid = url.username().to_string();
    let password = url
        .password()
        .map(|p| percent_decode_str(p).decode_utf8_lossy().to_string())
        .unwrap_or_default();
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(443);
    let q = query_map(&url);
    let (frag_name, desc) = split_fragment_and_description(url.fragment().unwrap_or(""));

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("tuic".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    if !password.is_empty() {
        obj.insert("uuid".into(), JsonValue::String(uuid));
        obj.insert("password".into(), JsonValue::String(password));
    } else {
        obj.insert("token".into(), JsonValue::String(uuid));
    }
    let cc = q
        .get("congestion_control")
        .or_else(|| q.get("congestion-controller"))
        .cloned()
        .unwrap_or_else(|| "bbr".to_string());
    obj.insert("congestion-controller".into(), JsonValue::String(cc));
    if let Some(udp_mode) = q.get("udp_relay_mode").or_else(|| q.get("udp-relay-mode")) {
        obj.insert("udp-relay-mode".into(), JsonValue::String(udp_mode.clone()));
    }
    if let Some(sni) = q.get("sni").filter(|s| !s.is_empty()) {
        obj.insert("sni".into(), JsonValue::String(sni.clone()));
    }
    if is_truthy(q.get("allow_insecure")) || is_truthy(q.get("insecure")) {
        obj.insert("skip-cert-verify".into(), JsonValue::Bool(true));
    }
    if is_truthy(q.get("disable_sni")) {
        obj.insert("disable-sni".into(), JsonValue::Bool(true));
    }
    if let Some(alpn) = q.get("alpn").filter(|s| !s.is_empty()) {
        let list: Vec<JsonValue> = alpn
            .split(',')
            .map(|a| JsonValue::String(a.trim().to_string()))
            .collect();
        obj.insert("alpn".into(), JsonValue::Array(list));
    }

    make_imported(frag_name, "tuic", server, port, desc, JsonValue::Object(obj))
}

fn parse_socks_uri(raw: &str) -> Option<ImportedProxy> {
    let rest = strip_prefix_ci(raw, "socks5://")
        .or_else(|| strip_prefix_ci(raw, "socks://"))?;
    let (main_part, frag_part) = match rest.split_once('#') {
        Some((a, b)) => (a, b),
        None => (rest, ""),
    };
    let (frag_name, desc) = split_fragment_and_description(frag_part);

    let normalized = if main_part.contains('@') {
        let (auth, hostport) = main_part.split_once('@')?;
        if !auth.contains(':') {
            if let Some(decoded_auth) = decode_base64_utf8(auth) {
                format!("https://{}@{}", decoded_auth, hostport)
            } else {
                format!("https://{}", main_part)
            }
        } else {
            format!("https://{}", main_part)
        }
    } else if let Some(decoded_full) = decode_base64_utf8(main_part.split('?').next().unwrap_or(main_part)) {
        format!("https://{}", decoded_full)
    } else {
        format!("https://{}", main_part)
    };

    let url = Url::parse(&normalized).ok()?;
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(1080);

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("socks5".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("udp".into(), JsonValue::Bool(true));

    if !url.username().is_empty() {
        obj.insert(
            "username".into(),
            JsonValue::String(
                percent_decode_str(url.username())
                    .decode_utf8_lossy()
                    .to_string(),
            ),
        );
    }
    if let Some(pw) = url.password() {
        obj.insert(
            "password".into(),
            JsonValue::String(percent_decode_str(pw).decode_utf8_lossy().to_string()),
        );
    }

    make_imported(frag_name, "socks5", server, port, desc, JsonValue::Object(obj))
}

fn parse_wg_uri(raw: &str) -> Option<ImportedProxy> {
    let rest = strip_prefix_ci(raw, "wireguard://").or_else(|| strip_prefix_ci(raw, "wg://"))?;
    let url = Url::parse(&format!("https://{}", rest)).ok()?;
    let private_key = percent_decode_str(url.username())
        .decode_utf8_lossy()
        .to_string();
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(51820);
    let q = query_map(&url);
    let (frag_name, desc) = split_fragment_and_description(url.fragment().unwrap_or(""));

    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), JsonValue::String(frag_name.clone()));
    obj.insert("type".into(), JsonValue::String("wireguard".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("private-key".into(), JsonValue::String(private_key));
    obj.insert("udp".into(), JsonValue::Bool(true));
    if let Some(pk) = q.get("publickey").or_else(|| q.get("pbk")) {
        obj.insert("public-key".into(), JsonValue::String(pk.clone()));
    }
    if let Some(addr) = q.get("address") {
        for part in addr.split(',') {
            let trimmed = part.trim();
            if trimmed.contains(':') {
                obj.insert("ipv6".into(), JsonValue::String(trimmed.to_string()));
            } else if !trimmed.is_empty() {
                obj.insert("ip".into(), JsonValue::String(trimmed.to_string()));
            }
        }
    }
    if let Some(mtu) = q.get("mtu").and_then(|m| m.parse::<u64>().ok()) {
        obj.insert("mtu".into(), JsonValue::Number(mtu.into()));
    }
    if let Some(res) = q.get("reserved") {
        let bytes: Vec<JsonValue> = res
            .split(',')
            .filter_map(|x| x.trim().parse::<u64>().ok())
            .map(|n| JsonValue::Number(n.into()))
            .collect();
        if bytes.len() == 3 {
            obj.insert("reserved".into(), JsonValue::Array(bytes));
        }
    }

    // Optional AmneziaWG query params
    let mut awg = serde_json::Map::new();
    for key in ["jc", "jmin", "jmax", "s1", "s2", "s3", "s4", "h1", "h2", "h3", "h4"] {
        if let Some(val) = q.get(key).and_then(|v| v.parse::<u64>().ok()) {
            awg.insert(key.into(), JsonValue::Number(val.into()));
        }
    }
    for key in ["i1", "i2", "i3", "i4", "i5"] {
        if let Some(val) = q.get(key).filter(|s| !s.is_empty()) {
            awg.insert(key.into(), JsonValue::String(val.clone()));
        }
    }
    if !awg.is_empty() {
        obj.insert("amnezia-wg-option".into(), JsonValue::Object(awg));
    }

    make_imported(
        frag_name,
        "wireguard",
        server,
        port,
        desc,
        JsonValue::Object(obj),
    )
}

fn parse_uri_line(line: &str) -> Option<ImportedProxy> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("vless://") {
        parse_vless_uri(trimmed)
    } else if lower.starts_with("vmess://") {
        parse_vmess_uri(trimmed)
    } else if lower.starts_with("trojan://") {
        parse_trojan_uri(trimmed)
    } else if lower.starts_with("ss://") {
        parse_ss_uri(trimmed)
    } else if lower.starts_with("hy2://") || lower.starts_with("hysteria2://") {
        parse_hysteria2_uri(trimmed)
    } else if lower.starts_with("tuic://") {
        parse_tuic_uri(trimmed)
    } else if lower.starts_with("socks://") || lower.starts_with("socks5://") {
        parse_socks_uri(trimmed)
    } else if lower.starts_with("wireguard://") || lower.starts_with("wg://") {
        parse_wg_uri(trimmed)
    } else {
        None
    }
}

fn parse_amneziawg_conf(text: &str) -> Option<ImportedProxy> {
    if !text.contains("[Interface]") || !text.contains("[Peer]") {
        return None;
    }
    let mut section = "";
    let mut iface: HashMap<String, String> = HashMap::new();
    let mut peer: HashMap<String, String> = HashMap::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("[Interface]") {
            section = "interface";
            continue;
        }
        if trimmed.eq_ignore_ascii_case("[Peer]") {
            section = "peer";
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if section == "interface" {
                iface.insert(key, val);
            } else if section == "peer" {
                peer.insert(key, val);
            }
        }
    }

    let endpoint = peer.get("endpoint")?;
    let url = Url::parse(&format!("http://{}", endpoint)).ok()?;
    let server = url.host_str()?.to_string();
    let port = url.port().unwrap_or(51820);
    let private_key = iface.get("privatekey")?.clone();
    let public_key = peer.get("publickey")?.clone();

    let mut obj = serde_json::Map::new();
    let name = format!("AmneziaWG ({})", server);
    obj.insert("name".into(), JsonValue::String(name.clone()));
    obj.insert("type".into(), JsonValue::String("wireguard".into()));
    obj.insert("server".into(), JsonValue::String(server.clone()));
    obj.insert("port".into(), JsonValue::Number(port.into()));
    obj.insert("private-key".into(), JsonValue::String(private_key));
    obj.insert("public-key".into(), JsonValue::String(public_key));
    obj.insert("udp".into(), JsonValue::Bool(true));
    obj.insert("remote-dns-resolve".into(), JsonValue::Bool(true));

    if let Some(psk) = peer.get("presharedkey").filter(|s| !s.is_empty()) {
        obj.insert("pre-shared-key".into(), JsonValue::String(psk.clone()));
    }
    if let Some(addr) = iface.get("address") {
        for part in addr.split(',') {
            let trimmed = part.trim();
            if trimmed.contains(':') {
                obj.insert("ipv6".into(), JsonValue::String(trimmed.to_string()));
            } else if !trimmed.is_empty() {
                obj.insert("ip".into(), JsonValue::String(trimmed.to_string()));
            }
        }
    }
    if let Some(dns) = iface.get("dns") {
        let dns_list: Vec<JsonValue> = dns
            .split(',')
            .map(|d| JsonValue::String(d.trim().to_string()))
            .filter(|v| v.as_str().map(|s| !s.is_empty()).unwrap_or(false))
            .collect();
        if !dns_list.is_empty() {
            obj.insert("dns".into(), JsonValue::Array(dns_list));
        }
    }
    if let Some(mtu) = iface.get("mtu").and_then(|m| m.parse::<u64>().ok()) {
        obj.insert("mtu".into(), JsonValue::Number(mtu.into()));
    }
    if let Some(res) = iface.get("reserved") {
        let bytes: Vec<JsonValue> = res
            .split(',')
            .filter_map(|x| x.trim().parse::<u64>().ok())
            .map(|n| JsonValue::Number(n.into()))
            .collect();
        if bytes.len() == 3 {
            obj.insert("reserved".into(), JsonValue::Array(bytes));
        }
    }

    let mut awg = serde_json::Map::new();
    for key in ["jc", "jmin", "jmax", "s1", "s2", "s3", "s4", "h1", "h2", "h3", "h4"] {
        if let Some(val) = iface.get(key).and_then(|v| v.parse::<u64>().ok()) {
            awg.insert(key.into(), JsonValue::Number(val.into()));
        }
    }
    for key in ["i1", "i2", "i3", "i4", "i5"] {
        if let Some(val) = iface.get(key).filter(|s| !s.is_empty()) {
            awg.insert(key.into(), JsonValue::String(val.clone()));
        }
    }
    if !awg.is_empty() {
        obj.insert("amnezia-wg-option".into(), JsonValue::Object(awg));
    }

    make_imported(name, "wireguard", server, port, None, JsonValue::Object(obj))
}

fn parse_clash_yaml(text: &str) -> Option<Vec<ImportedProxy>> {
    let val: YamlValue = serde_yaml::from_str(text).ok()?;
    let proxies_seq = val.get("proxies")?.as_sequence()?;
    let mut out = Vec::new();
    for p in proxies_seq {
        let json_val = serde_json::to_value(p).ok()?;
        let name = json_val
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let proto = json_val
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("proxy")
            .to_string();
        let server = json_val
            .get("server")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let port = json_val
            .get("port")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u16;
        if let Some(node) = make_imported(name, &proto, server, port, None, json_val) {
            out.push(node);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn pick_xray_node_name(
    ob: &JsonValue,
    fallback_remarks: Option<&str>,
    proto: &str,
) -> String {
    let ob_remarks = json_str(ob, "remarks")
        .or_else(|| json_str(ob, "remark"))
        .or_else(|| json_str(ob, "name"))
        .or_else(|| json_str(ob, "ps"));
    if let Some(r) = ob_remarks {
        return r.to_string();
    }

    if let Some(fr) = fallback_remarks.map(str::trim).filter(|s| !s.is_empty()) {
        return fr.to_string();
    }

    if let Some(tag) = json_str(ob, "tag") {
        return tag.to_string();
    }

    proto.to_uppercase()
}

fn json_str<'a>(val: &'a JsonValue, key: &str) -> Option<&'a str> {
    val.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn json_u64(val: &JsonValue, key: &str) -> Option<u64> {
    let v = val.get(key)?;
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    if let Some(f) = v.as_f64() {
        if f >= 0.0 && f <= (u64::MAX as f64) {
            return Some(f as u64);
        }
    }
    if let Some(s) = v.as_str() {
        return s.trim().parse::<u64>().ok();
    }
    None
}

fn json_bool(val: &JsonValue, key: &str) -> bool {
    match val.get(key) {
        Some(JsonValue::Bool(b)) => *b,
        Some(JsonValue::Number(n)) => n.as_u64() == Some(1),
        Some(JsonValue::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        }
        _ => false,
    }
}

fn copy_ws_headers(
    src: &JsonValue,
    target_headers: &mut serde_json::Map<String, JsonValue>,
) {
    if let Some(host) = json_str(src, "host").or_else(|| json_str(src, "Host")) {
        target_headers.insert("Host".into(), JsonValue::String(host.to_string()));
    }
    if let Some(hdrs) = src.get("headers").and_then(|v| v.as_object()) {
        for (k, v) in hdrs {
            if let Some(sv) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let key = if k.eq_ignore_ascii_case("host") {
                    "Host".to_string()
                } else {
                    k.clone()
                };
                target_headers.insert(key, JsonValue::String(sv.to_string()));
            }
        }
    }
}

fn extract_alpn_list(settings_obj: &JsonValue) -> Option<Vec<JsonValue>> {
    if let Some(arr) = settings_obj.get("alpn").and_then(|v| v.as_array()) {
        let list: Vec<JsonValue> = arr
            .iter()
            .filter_map(|item| item.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| JsonValue::String(s.to_string()))
            .collect();
        if !list.is_empty() {
            return Some(list);
        }
    } else if let Some(s) = json_str(settings_obj, "alpn") {
        let list: Vec<JsonValue> = s
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(|item| JsonValue::String(item.to_string()))
            .collect();
        if !list.is_empty() {
            return Some(list);
        }
    }
    None
}

fn apply_xray_stream_settings(
    ob: &JsonValue,
    sni_field_name: &str,
    m: &mut serde_json::Map<String, JsonValue>,
) {
    let Some(ss_val) = ob.get("streamSettings").filter(|v| v.is_object()) else {
        return;
    };

    let raw_net = json_str(ss_val, "network")
        .unwrap_or("tcp")
        .to_lowercase();
    let norm_net = match raw_net.as_str() {
        "raw" => "tcp",
        "splithttp" => "xhttp",
        other => other,
    };

    match norm_net {
        "tcp" => {
            let tcp_node = ss_val
                .get("rawSettings")
                .or_else(|| ss_val.get("tcpSettings"));
            let tcp_header_type = tcp_node
                .and_then(|t| t.get("header"))
                .and_then(|h| h.get("type"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            if tcp_header_type == "http" {
                m.insert("network".into(), JsonValue::String("http".into()));
                let mut http_opts = serde_json::Map::new();
                if let Some(req) = tcp_node
                    .and_then(|t| t.get("header"))
                    .and_then(|h| h.get("request"))
                {
                    if let Some(method) = json_str(req, "method") {
                        http_opts.insert("method".into(), JsonValue::String(method.to_string()));
                    }
                    if let Some(paths) = req.get("path").and_then(|v| v.as_array()) {
                        let list: Vec<JsonValue> = paths
                            .iter()
                            .filter_map(|p| p.as_str())
                            .map(|s| JsonValue::String(s.to_string()))
                            .collect();
                        if !list.is_empty() {
                            http_opts.insert("path".into(), JsonValue::Array(list));
                        }
                    }
                    if let Some(hdrs) = req.get("headers").and_then(|v| v.as_object()) {
                        let mut hmap = serde_json::Map::new();
                        for (k, v) in hdrs {
                            hmap.insert(k.clone(), v.clone());
                        }
                        if !hmap.is_empty() {
                            http_opts.insert("headers".into(), JsonValue::Object(hmap));
                        }
                    }
                }
                if !http_opts.is_empty() {
                    m.insert("http-opts".into(), JsonValue::Object(http_opts));
                }
            } else {
                m.insert("network".into(), JsonValue::String("tcp".into()));
            }
        }
        "ws" => {
            m.insert("network".into(), JsonValue::String("ws".into()));
            if let Some(ws) = ss_val.get("wsSettings") {
                let mut ws_opts = serde_json::Map::new();
                if let Some(path) = json_str(ws, "path") {
                    ws_opts.insert("path".into(), JsonValue::String(path.to_string()));
                }
                let mut headers = serde_json::Map::new();
                copy_ws_headers(ws, &mut headers);
                if !headers.is_empty() {
                    ws_opts.insert("headers".into(), JsonValue::Object(headers));
                }
                if !ws_opts.is_empty() {
                    m.insert("ws-opts".into(), JsonValue::Object(ws_opts));
                }
            }
        }
        "httpupgrade" => {
            m.insert("network".into(), JsonValue::String("ws".into()));
            let mut ws_opts = serde_json::Map::new();
            ws_opts.insert("v2ray-http-upgrade".into(), JsonValue::Bool(true));
            if let Some(hu) = ss_val.get("httpupgradeSettings") {
                if let Some(path) = json_str(hu, "path") {
                    ws_opts.insert("path".into(), JsonValue::String(path.to_string()));
                }
                let mut headers = serde_json::Map::new();
                copy_ws_headers(hu, &mut headers);
                if !headers.is_empty() {
                    ws_opts.insert("headers".into(), JsonValue::Object(headers));
                }
            }
            m.insert("ws-opts".into(), JsonValue::Object(ws_opts));
        }
        "grpc" => {
            m.insert("network".into(), JsonValue::String("grpc".into()));
            if let Some(grpc) = ss_val.get("grpcSettings") {
                let mut grpc_opts = serde_json::Map::new();
                if let Some(sn) = json_str(grpc, "serviceName")
                    .or_else(|| json_str(grpc, "service_name"))
                {
                    grpc_opts.insert(
                        "grpc-service-name".into(),
                        JsonValue::String(sn.to_string()),
                    );
                }
                if !grpc_opts.is_empty() {
                    m.insert("grpc-opts".into(), JsonValue::Object(grpc_opts));
                }
            }
        }
        "xhttp" => {
            m.insert("network".into(), JsonValue::String("xhttp".into()));
            if let Some(xh) = ss_val
                .get("xhttpSettings")
                .or_else(|| ss_val.get("splithttpSettings"))
            {
                let mut xh_opts = serde_json::Map::new();
                if let Some(path) = json_str(xh, "path") {
                    xh_opts.insert("path".into(), JsonValue::String(path.to_string()));
                }
                if let Some(host) = json_str(xh, "host") {
                    xh_opts.insert("host".into(), JsonValue::String(host.to_string()));
                }
                if let Some(mode) = json_str(xh, "mode") {
                    xh_opts.insert("mode".into(), JsonValue::String(mode.to_string()));
                }
                if !xh_opts.is_empty() {
                    m.insert("xhttp-opts".into(), JsonValue::Object(xh_opts));
                }
            }
        }
        "h2" | "http" => {
            m.insert("network".into(), JsonValue::String("h2".into()));
            if let Some(h2) = ss_val.get("httpSettings") {
                let mut h2_opts = serde_json::Map::new();
                if let Some(path) = json_str(h2, "path") {
                    h2_opts.insert("path".into(), JsonValue::String(path.to_string()));
                }
                if let Some(hosts) = h2.get("host").and_then(|v| v.as_array()) {
                    let list: Vec<JsonValue> = hosts
                        .iter()
                        .filter_map(|h| h.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| JsonValue::String(s.to_string()))
                        .collect();
                    if !list.is_empty() {
                        h2_opts.insert("host".into(), JsonValue::Array(list));
                    }
                } else if let Some(host) = json_str(h2, "host") {
                    h2_opts.insert(
                        "host".into(),
                        JsonValue::Array(vec![JsonValue::String(host.to_string())]),
                    );
                }
                if !h2_opts.is_empty() {
                    m.insert("h2-opts".into(), JsonValue::Object(h2_opts));
                }
            }
        }
        other => {
            m.insert("network".into(), JsonValue::String(other.to_string()));
        }
    }

    let security = json_str(ss_val, "security")
        .unwrap_or("none")
        .to_lowercase();

    match security.as_str() {
        "tls" => {
            m.insert("tls".into(), JsonValue::Bool(true));
            if let Some(tls) = ss_val.get("tlsSettings") {
                if let Some(sni) = json_str(tls, "serverName").or_else(|| json_str(tls, "sni")) {
                    m.insert(sni_field_name.into(), JsonValue::String(sni.to_string()));
                }
                if let Some(fp) = json_str(tls, "fingerprint").or_else(|| json_str(tls, "fp")) {
                    m.insert("client-fingerprint".into(), JsonValue::String(fp.to_string()));
                }
                if json_bool(tls, "allowInsecure") {
                    m.insert("skip-cert-verify".into(), JsonValue::Bool(true));
                }
                if let Some(alpn) = extract_alpn_list(tls) {
                    m.insert("alpn".into(), JsonValue::Array(alpn));
                }
            }
        }
        "reality" => {
            m.insert("tls".into(), JsonValue::Bool(true));
            if let Some(reality) = ss_val.get("realitySettings") {
                if let Some(sni) = json_str(reality, "serverName")
                    .or_else(|| json_str(reality, "sni"))
                {
                    m.insert(sni_field_name.into(), JsonValue::String(sni.to_string()));
                }
                if let Some(fp) =
                    json_str(reality, "fingerprint").or_else(|| json_str(reality, "fp"))
                {
                    m.insert("client-fingerprint".into(), JsonValue::String(fp.to_string()));
                }
                let mut ropts = serde_json::Map::new();
                if let Some(pbk) = json_str(reality, "publicKey")
                    .or_else(|| json_str(reality, "password"))
                    .or_else(|| json_str(reality, "pbk"))
                {
                    ropts.insert("public-key".into(), JsonValue::String(pbk.to_string()));
                }
                if let Some(sid) = reality
                    .get("shortId")
                    .or_else(|| reality.get("sid"))
                    .and_then(|v| v.as_str())
                {
                    ropts.insert("short-id".into(), JsonValue::String(sid.trim().to_string()));
                }
                if let Some(spx) = json_str(reality, "spiderX").or_else(|| json_str(reality, "spx")) {
                    ropts.insert("spider-x".into(), JsonValue::String(spx.to_string()));
                }
                if !ropts.is_empty() {
                    m.insert("reality-opts".into(), JsonValue::Object(ropts));
                }
            }
            if !m.contains_key("alpn") {
                if let Some(tls) = ss_val.get("tlsSettings") {
                    if let Some(alpn) = extract_alpn_list(tls) {
                        m.insert("alpn".into(), JsonValue::Array(alpn));
                    }
                }
            }
        }
        _ => {}
    }

    // Optional Hysteria2 obfuscation inside streamSettings
    if let Some(hy2) = ss_val
        .get("hy2Settings")
        .or_else(|| ss_val.get("hysteriaSettings"))
    {
        if let Some(obfs_obj) = hy2.get("obfs") {
            if let Some(obfs_type) = json_str(obfs_obj, "type") {
                m.insert("obfs".into(), JsonValue::String(obfs_type.to_string()));
            }
            if let Some(opw) = json_str(obfs_obj, "password") {
                m.insert("obfs-password".into(), JsonValue::String(opw.to_string()));
            }
        }
    }
}

#[derive(Default)]
struct JsonParseStats {
    skip_reasons: Vec<String>,
    fallback_reasons: Vec<String>,
    sample_remarks: Vec<String>,
}

impl JsonParseStats {
    fn record_remark(&mut self, rem: Option<&str>) {
        if let Some(r) = rem.map(str::trim).filter(|s| !s.is_empty()) {
            let safe = redact_preview(r, 70);
            if !self.sample_remarks.iter().any(|x| x == &safe) && self.sample_remarks.len() < 3 {
                self.sample_remarks.push(safe);
            }
        }
    }

    fn record_skip(&mut self, proto: &str, reason: String) {
        let is_primary = matches!(
            proto,
            "vless" | "vmess" | "trojan" | "ss" | "hysteria2" | "wireguard" | "tuic"
        );
        let list = if is_primary {
            &mut self.skip_reasons
        } else {
            &mut self.fallback_reasons
        };
        if !list.iter().any(|x| x == &reason) && list.len() < 5 {
            list.push(reason);
        }
    }

    fn summary_suffix(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.sample_remarks.is_empty() {
            parts.push(format!("remarks: «{}»", self.sample_remarks.join("», «")));
        }
        let reasons = if !self.skip_reasons.is_empty() {
            &self.skip_reasons
        } else {
            &self.fallback_reasons
        };
        if !reasons.is_empty() {
            parts.push(format!("причины пропуска: {}", reasons.join("; ")));
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("; "))
        }
    }
}

fn try_make_imported_checked(
    name: String,
    proto: &str,
    server: String,
    port: u64,
    description: Option<String>,
    mihomo_config: JsonValue,
    stats: &mut JsonParseStats,
) -> Option<ImportedProxy> {
    if is_junk_host(&server) {
        stats.record_skip(
            proto,
            format!("{}: локальный/пустой address='{}'", proto, server),
        );
        return None;
    }
    if port == 0 || port > u16::MAX as u64 {
        stats.record_skip(proto, format!("{}: некорректный port={}", proto, port));
        return None;
    }
    if is_junk_banner_name(&name) {
        stats.record_skip(
            proto,
            format!(
                "{}: имя/remarks «{}» отфильтровано как инфо-баннер",
                proto,
                redact_preview(&name, 60)
            ),
        );
        return None;
    }
    make_imported(name, proto, server, port as u16, description, mihomo_config)
}

fn validate_xray_reality(
    ob: &JsonValue,
    m: &serde_json::Map<String, JsonValue>,
) -> Result<(), &'static str> {
    let sec = ob
        .get("streamSettings")
        .and_then(|s| json_str(s, "security"))
        .unwrap_or("")
        .to_lowercase();
    if sec == "reality" {
        let has_pbk = m
            .get("reality-opts")
            .and_then(|r| r.get("public-key"))
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if !has_pbk {
            return Err("отсутствует publicKey/password для REALITY");
        }
    }
    Ok(())
}

fn convert_singbox_outbound(
    ob: &JsonValue,
    proto_norm: &str,
    name: String,
    srv: &str,
    prt: u64,
    stats: &mut JsonParseStats,
) -> Option<ImportedProxy> {
    let sni_field = match proto_norm {
        "trojan" | "hysteria2" | "tuic" => "sni",
        _ => "servername",
    };

    let mut m = serde_json::Map::new();
    m.insert("name".into(), JsonValue::String(name.clone()));
    m.insert("type".into(), JsonValue::String(proto_norm.to_string()));
    m.insert("server".into(), JsonValue::String(srv.to_string()));
    m.insert("port".into(), JsonValue::Number(prt.into()));
    m.insert("udp".into(), JsonValue::Bool(true));

    match proto_norm {
        "vless" => {
            let Some(uuid) = json_str(ob, "uuid") else {
                stats.record_skip(proto_norm, "vless (sing-box): отсутствует uuid".to_string());
                return None;
            };
            m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
            if let Some(flow) = json_str(ob, "flow") {
                m.insert("flow".into(), JsonValue::String(flow.to_string()));
            }
            let pe = json_str(ob, "packet_encoding")
                .or_else(|| json_str(ob, "packet-encoding"))
                .unwrap_or("xudp");
            m.insert("packet-encoding".into(), JsonValue::String(pe.to_string()));
        }
        "vmess" => {
            let Some(uuid) = json_str(ob, "uuid") else {
                stats.record_skip(proto_norm, "vmess (sing-box): отсутствует uuid".to_string());
                return None;
            };
            m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
            let aid = json_u64(ob, "alter_id")
                .or_else(|| json_u64(ob, "alterId"))
                .unwrap_or(0);
            let cipher = json_str(ob, "security")
                .or_else(|| json_str(ob, "cipher"))
                .unwrap_or("auto");
            m.insert("alterId".into(), JsonValue::Number(aid.into()));
            m.insert("cipher".into(), JsonValue::String(cipher.to_string()));
        }
        "trojan" => {
            if let Some(pw) = json_str(ob, "password") {
                m.insert("password".into(), JsonValue::String(pw.to_string()));
            }
        }
        "ss" => {
            let cipher = json_str(ob, "method")
                .or_else(|| json_str(ob, "cipher"))
                .unwrap_or("aes-128-gcm");
            m.insert("cipher".into(), JsonValue::String(cipher.to_string()));
            if let Some(pw) = json_str(ob, "password") {
                m.insert("password".into(), JsonValue::String(pw.to_string()));
            }
        }
        "hysteria2" => {
            if let Some(pw) = json_str(ob, "password") {
                m.insert("password".into(), JsonValue::String(pw.to_string()));
            }
            if let Some(ports) = ob.get("server_ports").and_then(|v| v.as_array()) {
                let joined: Vec<&str> = ports.iter().filter_map(|p| p.as_str()).collect();
                if !joined.is_empty() {
                    m.insert("ports".into(), JsonValue::String(joined.join(",")));
                }
            }
            if let Some(obfs) = ob.get("obfs") {
                if let Some(otype) = json_str(obfs, "type") {
                    m.insert("obfs".into(), JsonValue::String(otype.to_string()));
                }
                if let Some(opw) = json_str(obfs, "password") {
                    m.insert("obfs-password".into(), JsonValue::String(opw.to_string()));
                }
            }
        }
        "tuic" => {
            if let Some(uuid) = json_str(ob, "uuid") {
                m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
            }
            if let Some(pw) = json_str(ob, "password") {
                m.insert("password".into(), JsonValue::String(pw.to_string()));
            }
            if let Some(cc) = json_str(ob, "congestion_control") {
                m.insert(
                    "congestion-controller".into(),
                    JsonValue::String(cc.to_string()),
                );
            }
        }
        "socks5" => {
            if let Some(u) = json_str(ob, "username") {
                m.insert("username".into(), JsonValue::String(u.to_string()));
            }
            if let Some(p) = json_str(ob, "password") {
                m.insert("password".into(), JsonValue::String(p.to_string()));
            }
        }
        _ => {}
    }

    // Parse sing-box `tls` object (`tls.enabled`, `tls.server_name`, `tls.utls.fingerprint`, `tls.reality`)
    if let Some(tls) = ob.get("tls").filter(|v| v.is_object()) {
        let enabled = !tls.get("enabled").is_some() || json_bool(tls, "enabled");
        if enabled {
            m.insert("tls".into(), JsonValue::Bool(true));
            if let Some(sni) = json_str(tls, "server_name")
                .or_else(|| json_str(tls, "serverName"))
                .or_else(|| json_str(tls, "sni"))
            {
                m.insert(sni_field.into(), JsonValue::String(sni.to_string()));
            }
            if json_bool(tls, "insecure") || json_bool(tls, "skip-cert-verify") {
                m.insert("skip-cert-verify".into(), JsonValue::Bool(true));
            }
            if let Some(alpn) = extract_alpn_list(tls) {
                m.insert("alpn".into(), JsonValue::Array(alpn));
            }
            if let Some(fp) = tls
                .get("utls")
                .and_then(|u| json_str(u, "fingerprint"))
                .or_else(|| json_str(tls, "fingerprint"))
            {
                m.insert("client-fingerprint".into(), JsonValue::String(fp.to_string()));
            }
            if let Some(reality) = tls.get("reality").filter(|v| v.is_object()) {
                let r_enabled = !reality.get("enabled").is_some() || json_bool(reality, "enabled");
                if r_enabled {
                    let Some(pbk) = json_str(reality, "public_key")
                        .or_else(|| json_str(reality, "publicKey"))
                        .or_else(|| json_str(reality, "password"))
                        .or_else(|| json_str(reality, "pbk"))
                    else {
                        stats.record_skip(
                            proto_norm,
                            format!("{} (sing-box): отсутствует public_key для REALITY", proto_norm),
                        );
                        return None;
                    };
                    let mut ropts = serde_json::Map::new();
                    ropts.insert("public-key".into(), JsonValue::String(pbk.to_string()));
                    if let Some(sid) = reality
                        .get("short_id")
                        .or_else(|| reality.get("shortId"))
                        .or_else(|| reality.get("sid"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        ropts.insert("short-id".into(), JsonValue::String(sid.to_string()));
                    }
                    m.insert("reality-opts".into(), JsonValue::Object(ropts));
                }
            }
        }
    } else if json_bool(ob, "tls") {
        m.insert("tls".into(), JsonValue::Bool(true));
    }

    // Parse sing-box `transport` object
    if let Some(tr) = ob.get("transport").filter(|v| v.is_object()) {
        let tr_type = json_str(tr, "type").unwrap_or("tcp").to_lowercase();
        match tr_type.as_str() {
            "ws" | "httpupgrade" => {
                m.insert("network".into(), JsonValue::String("ws".into()));
                let mut ws_opts = serde_json::Map::new();
                if tr_type == "httpupgrade" {
                    ws_opts.insert("v2ray-http-upgrade".into(), JsonValue::Bool(true));
                }
                if let Some(path) = json_str(tr, "path") {
                    ws_opts.insert("path".into(), JsonValue::String(path.to_string()));
                }
                let mut headers = serde_json::Map::new();
                copy_ws_headers(tr, &mut headers);
                if !headers.is_empty() {
                    ws_opts.insert("headers".into(), JsonValue::Object(headers));
                }
                if !ws_opts.is_empty() {
                    m.insert("ws-opts".into(), JsonValue::Object(ws_opts));
                }
            }
            "grpc" => {
                m.insert("network".into(), JsonValue::String("grpc".into()));
                let mut grpc_opts = serde_json::Map::new();
                if let Some(sn) = json_str(tr, "service_name")
                    .or_else(|| json_str(tr, "serviceName"))
                {
                    grpc_opts.insert("grpc-service-name".into(), JsonValue::String(sn.to_string()));
                }
                if !grpc_opts.is_empty() {
                    m.insert("grpc-opts".into(), JsonValue::Object(grpc_opts));
                }
            }
            "http" | "h2" => {
                m.insert("network".into(), JsonValue::String("h2".into()));
                let mut h2_opts = serde_json::Map::new();
                if let Some(path) = json_str(tr, "path") {
                    h2_opts.insert("path".into(), JsonValue::String(path.to_string()));
                }
                if let Some(hosts) = tr.get("host").and_then(|v| v.as_array()) {
                    let list: Vec<JsonValue> = hosts
                        .iter()
                        .filter_map(|h| h.as_str())
                        .map(|s| JsonValue::String(s.to_string()))
                        .collect();
                    if !list.is_empty() {
                        h2_opts.insert("host".into(), JsonValue::Array(list));
                    }
                } else if let Some(host) = json_str(tr, "host") {
                    h2_opts.insert(
                        "host".into(),
                        JsonValue::Array(vec![JsonValue::String(host.to_string())]),
                    );
                }
                if !h2_opts.is_empty() {
                    m.insert("h2-opts".into(), JsonValue::Object(h2_opts));
                }
            }
            "xhttp" | "splithttp" => {
                m.insert("network".into(), JsonValue::String("xhttp".into()));
                let mut xh = serde_json::Map::new();
                if let Some(path) = json_str(tr, "path") {
                    xh.insert("path".into(), JsonValue::String(path.to_string()));
                }
                if let Some(host) = json_str(tr, "host") {
                    xh.insert("host".into(), JsonValue::String(host.to_string()));
                }
                if let Some(mode) = json_str(tr, "mode") {
                    xh.insert("mode".into(), JsonValue::String(mode.to_string()));
                }
                if !xh.is_empty() {
                    m.insert("xhttp-opts".into(), JsonValue::Object(xh));
                }
            }
            _ => {}
        }
    }

    if ob.get("streamSettings").is_some() {
        apply_xray_stream_settings(ob, sni_field, &mut m);
        if let Err(err) = validate_xray_reality(ob, &m) {
            stats.record_skip(proto_norm, format!("{}: {}", proto_norm, err));
            return None;
        }
    }

    try_make_imported_checked(
        name,
        proto_norm,
        srv.to_string(),
        prt,
        None,
        JsonValue::Object(m),
        stats,
    )
}

fn parse_xray_outbound_all(
    ob: &JsonValue,
    fallback_remarks: Option<&str>,
    stats: &mut JsonParseStats,
) -> Vec<(ImportedProxy, Option<String>)> {
    let mut out = Vec::new();
    let raw_proto = ob
        .get("protocol")
        .or_else(|| ob.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();

    if matches!(
        raw_proto.as_str(),
        "" | "freedom"
            | "blackhole"
            | "direct"
            | "dns"
            | "block"
            | "fragment"
            | "loopback"
            | "reject"
            | "selector"
            | "urltest"
    ) {
        return out;
    }

    let proto_norm = match raw_proto.as_str() {
        "shadowsocks" => "ss",
        "hysteria" => "hysteria2",
        "socks" => "socks5",
        other => other,
    };
    let ob_tag = json_str(ob, "tag").map(str::to_string);
    let name = pick_xray_node_name(ob, fallback_remarks, proto_norm);
    stats.record_remark(fallback_remarks.or(ob_tag.as_deref()));

    // 1. Sing-box outbound style (top-level server + server_port / port)
    if let (Some(srv), Some(prt)) = (
        json_str(ob, "server"),
        json_u64(ob, "server_port").or_else(|| json_u64(ob, "port")),
    ) {
        if let Some(node) = convert_singbox_outbound(ob, proto_norm, name, srv, prt, stats) {
            out.push((node, ob_tag));
        }
        return out;
    }

    let settings = ob.get("settings").unwrap_or(ob);

    // 2. Xray WireGuard outbound
    if proto_norm == "wireguard" {
        let Some(peer) = settings
            .get("peers")
            .and_then(|p| p.as_array())
            .and_then(|a| a.first())
        else {
            stats.record_skip("wireguard", "wireguard: отсутствует peers[0]".to_string());
            return out;
        };
        let Some(ep) = json_str(peer, "endpoint") else {
            stats.record_skip("wireguard", "wireguard: отсутствует endpoint".to_string());
            return out;
        };
        let Ok(ep_url) = Url::parse(&format!("http://{}", ep)) else {
            stats.record_skip("wireguard", "wireguard: некорректный endpoint".to_string());
            return out;
        };
        let Some(server) = ep_url.host_str().map(str::to_string) else {
            stats.record_skip("wireguard", "wireguard: отсутствует хост endpoint".to_string());
            return out;
        };
        let port = ep_url.port().unwrap_or(51820) as u64;
        let Some(secret_key) = json_str(settings, "secretKey") else {
            stats.record_skip("wireguard", "wireguard: отсутствует secretKey".to_string());
            return out;
        };
        let Some(public_key) = json_str(peer, "publicKey") else {
            stats.record_skip("wireguard", "wireguard: отсутствует peer.publicKey".to_string());
            return out;
        };

        let mut m = serde_json::Map::new();
        m.insert("name".into(), JsonValue::String(name.clone()));
        m.insert("type".into(), JsonValue::String("wireguard".into()));
        m.insert("server".into(), JsonValue::String(server.clone()));
        m.insert("port".into(), JsonValue::Number(port.into()));
        m.insert("private-key".into(), JsonValue::String(secret_key.to_string()));
        m.insert("public-key".into(), JsonValue::String(public_key.to_string()));
        m.insert("udp".into(), JsonValue::Bool(true));

        if let Some(psk) = json_str(peer, "preSharedKey") {
            m.insert("pre-shared-key".into(), JsonValue::String(psk.to_string()));
        }
        if let Some(addrs) = settings.get("address").and_then(|v| v.as_array()) {
            for item in addrs {
                if let Some(addr_str) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    if addr_str.contains(':') {
                        m.insert("ipv6".into(), JsonValue::String(addr_str.to_string()));
                    } else {
                        m.insert("ip".into(), JsonValue::String(addr_str.to_string()));
                    }
                }
            }
        }
        if let Some(mtu) = json_u64(settings, "mtu") {
            m.insert("mtu".into(), JsonValue::Number(mtu.into()));
        }
        if let Some(res) = settings.get("reserved").and_then(|v| v.as_array()) {
            if res.len() == 3 {
                m.insert("reserved".into(), JsonValue::Array(res.clone()));
            }
        }

        if let Some(node) =
            try_make_imported_checked(name, "wireguard", server, port, None, JsonValue::Object(m), stats)
        {
            out.push((node, ob_tag));
        }
        return out;
    }

    // 3. Xray classic vnext-based protocols (VLESS / VMess / Trojan) — iterate ALL entries in vnext
    let vnext_items: Vec<&JsonValue> = match settings.get("vnext") {
        Some(JsonValue::Array(arr)) => arr.iter().collect(),
        Some(obj @ JsonValue::Object(_)) => vec![obj],
        _ => Vec::new(),
    };

    if !vnext_items.is_empty() {
        for vnext in vnext_items {
            let Some(srv) = json_str(vnext, "address").or_else(|| json_str(vnext, "server")) else {
                stats.record_skip(
                    proto_norm,
                    format!("{}: отсутствует address в settings.vnext", proto_norm),
                );
                continue;
            };
            let Some(prt) = json_u64(vnext, "port").or_else(|| json_u64(vnext, "server_port"))
            else {
                stats.record_skip(
                    proto_norm,
                    format!("{}: отсутствует или некорректен port в settings.vnext", proto_norm),
                );
                continue;
            };

            let user = vnext
                .get("users")
                .and_then(|u| u.as_array())
                .and_then(|a| a.first());
            let mut m = serde_json::Map::new();
            m.insert("name".into(), JsonValue::String(name.clone()));
            m.insert("type".into(), JsonValue::String(proto_norm.to_string()));
            m.insert("server".into(), JsonValue::String(srv.to_string()));
            m.insert("port".into(), JsonValue::Number(prt.into()));
            m.insert("udp".into(), JsonValue::Bool(true));

            match proto_norm {
                "vless" => {
                    let Some(uuid) = user
                        .and_then(|u| json_str(u, "id").or_else(|| json_str(u, "uuid")))
                        .or_else(|| json_str(vnext, "id"))
                        .or_else(|| json_str(settings, "id"))
                    else {
                        stats.record_skip(
                            proto_norm,
                            "vless: отсутствует uuid (users[0].id / settings.id)".to_string(),
                        );
                        continue;
                    };
                    m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
                    m.insert("packet-encoding".into(), JsonValue::String("xudp".into()));
                    if let Some(flow) = user
                        .and_then(|u| json_str(u, "flow"))
                        .or_else(|| json_str(settings, "flow"))
                    {
                        m.insert("flow".into(), JsonValue::String(flow.to_string()));
                    }
                    if let Some(enc) = user
                        .and_then(|u| json_str(u, "encryption"))
                        .or_else(|| json_str(settings, "encryption"))
                        .filter(|s| *s != "none")
                    {
                        m.insert("encryption".into(), JsonValue::String(enc.to_string()));
                    }
                    apply_xray_stream_settings(ob, "servername", &mut m);
                }
                "vmess" => {
                    let Some(uuid) = user
                        .and_then(|u| json_str(u, "id").or_else(|| json_str(u, "uuid")))
                        .or_else(|| json_str(vnext, "id"))
                        .or_else(|| json_str(settings, "id"))
                    else {
                        stats.record_skip(
                            proto_norm,
                            "vmess: отсутствует uuid (users[0].id / settings.id)".to_string(),
                        );
                        continue;
                    };
                    let aid = user
                        .and_then(|u| json_u64(u, "alterId").or_else(|| json_u64(u, "alter_id")))
                        .unwrap_or(0);
                    let cipher = user
                        .and_then(|u| json_str(u, "security").or_else(|| json_str(u, "cipher")))
                        .unwrap_or("auto");
                    m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
                    m.insert("alterId".into(), JsonValue::Number(aid.into()));
                    m.insert("cipher".into(), JsonValue::String(cipher.to_string()));
                    apply_xray_stream_settings(ob, "servername", &mut m);
                }
                "trojan" => {
                    let pw = user
                        .and_then(|u| json_str(u, "password").or_else(|| json_str(u, "id")))
                        .unwrap_or("");
                    m.insert("password".into(), JsonValue::String(pw.to_string()));
                    apply_xray_stream_settings(ob, "sni", &mut m);
                }
                _ => {
                    if let Some(uuid) = user.and_then(|u| json_str(u, "id")) {
                        m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
                    }
                    apply_xray_stream_settings(ob, "servername", &mut m);
                }
            }

            if let Err(err) = validate_xray_reality(ob, &m) {
                stats.record_skip(proto_norm, format!("{}: {}", proto_norm, err));
                continue;
            }

            if let Some(node) = try_make_imported_checked(
                name.clone(),
                proto_norm,
                srv.to_string(),
                prt,
                None,
                JsonValue::Object(m),
                stats,
            ) {
                out.push((node, ob_tag.clone()));
            }
        }
        return out;
    }

    // 4. Xray servers-based or new flat-settings Xray 25+ format (address/port/id/flow directly under settings)
    let server_entries: Vec<&JsonValue> = match settings.get("servers") {
        Some(JsonValue::Array(arr)) if !arr.is_empty() => arr.iter().collect(),
        _ => vec![settings],
    };

    for server_entry in server_entries {
        let Some(srv) = json_str(server_entry, "address").or_else(|| json_str(server_entry, "server"))
        else {
            stats.record_skip(
                proto_norm,
                format!("{}: отсутствует address", proto_norm),
            );
            continue;
        };
        let Some(prt) =
            json_u64(server_entry, "port").or_else(|| json_u64(server_entry, "server_port"))
        else {
            stats.record_skip(
                proto_norm,
                format!("{}: отсутствует или некорректен port", proto_norm),
            );
            continue;
        };

        let mut m = serde_json::Map::new();
        m.insert("name".into(), JsonValue::String(name.clone()));
        m.insert("type".into(), JsonValue::String(proto_norm.to_string()));
        m.insert("server".into(), JsonValue::String(srv.to_string()));
        m.insert("port".into(), JsonValue::Number(prt.into()));
        m.insert("udp".into(), JsonValue::Bool(true));

        match proto_norm {
            "vless" => {
                let Some(uuid) = json_str(server_entry, "id")
                    .or_else(|| json_str(server_entry, "uuid"))
                    .or_else(|| {
                        server_entry
                            .get("users")
                            .and_then(|u| u.as_array())
                            .and_then(|a| a.first())
                            .and_then(|u| json_str(u, "id"))
                    })
                else {
                    stats.record_skip(
                        proto_norm,
                        "vless: отсутствует uuid (settings.id / users[0].id)".to_string(),
                    );
                    continue;
                };
                m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
                m.insert("packet-encoding".into(), JsonValue::String("xudp".into()));
                if let Some(flow) = json_str(server_entry, "flow") {
                    m.insert("flow".into(), JsonValue::String(flow.to_string()));
                }
                if let Some(enc) =
                    json_str(server_entry, "encryption").filter(|s| *s != "none")
                {
                    m.insert("encryption".into(), JsonValue::String(enc.to_string()));
                }
                apply_xray_stream_settings(ob, "servername", &mut m);
            }
            "vmess" => {
                let Some(uuid) =
                    json_str(server_entry, "id").or_else(|| json_str(server_entry, "uuid"))
                else {
                    stats.record_skip(
                        proto_norm,
                        "vmess: отсутствует uuid (settings.id)".to_string(),
                    );
                    continue;
                };
                let aid = json_u64(server_entry, "alterId")
                    .or_else(|| json_u64(server_entry, "alter_id"))
                    .unwrap_or(0);
                let cipher = json_str(server_entry, "security")
                    .or_else(|| json_str(server_entry, "cipher"))
                    .unwrap_or("auto");
                m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
                m.insert("alterId".into(), JsonValue::Number(aid.into()));
                m.insert("cipher".into(), JsonValue::String(cipher.to_string()));
                apply_xray_stream_settings(ob, "servername", &mut m);
            }
            "trojan" => {
                if let Some(pw) =
                    json_str(server_entry, "password").or_else(|| json_str(server_entry, "id"))
                {
                    m.insert("password".into(), JsonValue::String(pw.to_string()));
                }
                apply_xray_stream_settings(ob, "sni", &mut m);
            }
            "ss" => {
                let cipher = json_str(server_entry, "method")
                    .or_else(|| json_str(server_entry, "cipher"))
                    .unwrap_or("aes-128-gcm");
                let pw = json_str(server_entry, "password").unwrap_or("");
                m.insert("cipher".into(), JsonValue::String(cipher.to_string()));
                m.insert("password".into(), JsonValue::String(pw.to_string()));
                apply_xray_stream_settings(ob, "servername", &mut m);
            }
            "hysteria2" => {
                if let Some(pw) = json_str(server_entry, "password")
                    .or_else(|| json_str(server_entry, "auth"))
                    .or_else(|| json_str(settings, "auth"))
                {
                    m.insert("password".into(), JsonValue::String(pw.to_string()));
                }
                apply_xray_stream_settings(ob, "sni", &mut m);
            }
            "tuic" => {
                if let Some(uuid) = json_str(server_entry, "id")
                    .or_else(|| json_str(server_entry, "uuid"))
                {
                    m.insert("uuid".into(), JsonValue::String(uuid.to_string()));
                }
                if let Some(pw) = json_str(server_entry, "password") {
                    m.insert("password".into(), JsonValue::String(pw.to_string()));
                }
                apply_xray_stream_settings(ob, "sni", &mut m);
            }
            "socks5" => {
                let user_obj = server_entry
                    .get("users")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .unwrap_or(server_entry);
                if let Some(u) = json_str(user_obj, "user")
                    .or_else(|| json_str(user_obj, "username"))
                {
                    m.insert("username".into(), JsonValue::String(u.to_string()));
                }
                if let Some(p) = json_str(user_obj, "pass")
                    .or_else(|| json_str(user_obj, "password"))
                {
                    m.insert("password".into(), JsonValue::String(p.to_string()));
                }
            }
            _ => {
                apply_xray_stream_settings(ob, "servername", &mut m);
            }
        }

        if let Err(err) = validate_xray_reality(ob, &m) {
            stats.record_skip(proto_norm, format!("{}: {}", proto_norm, err));
            continue;
        }

        if let Some(node) = try_make_imported_checked(
            name.clone(),
            proto_norm,
            srv.to_string(),
            prt,
            None,
            JsonValue::Object(m),
            stats,
        ) {
            out.push((node, ob_tag.clone()));
        }
    }

    out
}

fn collect_json_value_nodes(
    val: &JsonValue,
    inherited_remarks: Option<&str>,
    out: &mut Vec<ImportedProxy>,
    stats: &mut JsonParseStats,
) {
    match val {
        JsonValue::String(s) => {
            let trimmed = s.trim();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if let Ok(nested) = serde_json::from_str::<JsonValue>(trimmed) {
                    collect_json_value_nodes(&nested, inherited_remarks, out, stats);
                    return;
                }
            }
            for line in trimmed.lines() {
                if let Some(node) = parse_uri_line(line) {
                    out.push(node);
                }
            }
        }
        JsonValue::Array(arr) => {
            for item in arr {
                collect_json_value_nodes(item, inherited_remarks, out, stats);
            }
        }
        JsonValue::Object(map) => {
            let obj_remarks = json_str(val, "remarks")
                .or_else(|| json_str(val, "remark"))
                .or_else(|| json_str(val, "name"))
                .or_else(|| json_str(val, "title"))
                .or_else(|| json_str(val, "ps"))
                .or(inherited_remarks);
            stats.record_remark(obj_remarks);

            let before_len = out.len();

            if let Some(outbounds) = map.get("outbounds").and_then(|v| v.as_array()) {
                let mut config_nodes: Vec<(ImportedProxy, Option<String>)> = Vec::new();
                for ob in outbounds {
                    let extracted = parse_xray_outbound_all(ob, obj_remarks, stats);
                    if !extracted.is_empty() {
                        config_nodes.extend(extracted);
                    } else if let Some(s) = ob.as_str() {
                        if let Some(node) = parse_uri_line(s) {
                            config_nodes.push((node, None));
                        }
                    }
                }

                let multi = config_nodes.len() > 1;
                for (mut node, ob_tag) in config_nodes {
                    if multi {
                        if let Some(tag) = ob_tag
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            let new_name = match obj_remarks.map(str::trim).filter(|s| !s.is_empty()) {
                                Some(rem) if !rem.eq_ignore_ascii_case(tag) => {
                                    format!("{} • {}", rem, tag)
                                }
                                _ => tag.to_string(),
                            };
                            node.name = new_name.clone();
                            if let Some(obj) = node.mihomo_config.as_object_mut() {
                                obj.insert("name".into(), JsonValue::String(new_name));
                            }
                        }
                    }
                    out.push(node);
                }
            }

            if let Some(proxies) = map.get("proxies").and_then(|v| v.as_array()) {
                for p in proxies {
                    let name = json_str(p, "name").unwrap_or("").to_string();
                    let proto = json_str(p, "type").unwrap_or("proxy").to_string();
                    let server = json_str(p, "server").unwrap_or("").to_string();
                    let port = json_u64(p, "port").unwrap_or(0);
                    if let Some(node) =
                        try_make_imported_checked(name, &proto, server, port, None, p.clone(), stats)
                    {
                        out.push(node);
                    }
                }
            }

            for wrapper_key in ["config", "xray", "profile", "xrayConfig", "outbound", "data"] {
                if let Some(inner) = map.get(wrapper_key) {
                    let recurse = match inner {
                        JsonValue::Object(_) | JsonValue::Array(_) => true,
                        JsonValue::String(s) => {
                            let st = s.trim_start();
                            st.starts_with('{') || st.starts_with('[') || st.contains("://")
                        }
                        _ => false,
                    };
                    if recurse {
                        collect_json_value_nodes(inner, obj_remarks, out, stats);
                    }
                }
            }

            if out.len() == before_len
                && (map.contains_key("protocol")
                    || map.contains_key("type")
                    || map.contains_key("server")
                    || map.contains_key("settings"))
            {
                for (node, _) in parse_xray_outbound_all(val, obj_remarks, stats) {
                    out.push(node);
                }
            }
        }
        _ => {}
    }
}

fn parse_ndjson_values(text: &str) -> Option<Vec<JsonValue>> {
    let mut vals = Vec::new();
    let mut non_empty = 0usize;
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with("//") {
            continue;
        }
        non_empty += 1;
        if !(t.starts_with('{') || t.starts_with('[')) {
            return None;
        }
        let parsed = serde_json::from_str::<JsonValue>(t).ok()?;
        vals.push(parsed);
    }
    if non_empty > 0 && !vals.is_empty() {
        Some(vals)
    } else {
        None
    }
}

fn parse_json_outbounds(text: &str) -> (Option<Vec<ImportedProxy>>, Option<String>) {
    let trimmed = text.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return (None, None);
    }

    let mut out = Vec::new();
    let mut stats = JsonParseStats::default();
    if let Ok(val) = serde_json::from_str::<JsonValue>(trimmed) {
        collect_json_value_nodes(&val, None, &mut out, &mut stats);
    } else if let Some(lines) = parse_ndjson_values(trimmed) {
        for val in &lines {
            collect_json_value_nodes(val, None, &mut out, &mut stats);
        }
    }

    if out.is_empty() {
        (None, stats.summary_suffix())
    } else {
        (Some(out), None)
    }
}

fn redact_preview(raw: &str, max_chars: usize) -> String {
    let single_line: String = raw
        .trim()
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let sanitized = if let Some(scheme_idx) = single_line.find("://") {
        let after_scheme = scheme_idx + 3;
        if let Some(rel_at) = single_line[after_scheme..].find('@') {
            format!(
                "{}://***@{}",
                &single_line[..scheme_idx],
                &single_line[after_scheme + rel_at + 1..]
            )
        } else {
            single_line
        }
    } else {
        single_line
    };
    let no_query = match sanitized.split_once('?') {
        Some((head, _)) => format!("{}?***", head),
        None => sanitized,
    };
    let mut chars = no_query.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", truncated.trim_end())
    } else {
        truncated
    }
}

fn is_safe_schema_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 24
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn collect_json_proto_network_hints(
    val: &JsonValue,
    parent_key: &str,
    depth: usize,
    protocols: &mut Vec<String>,
    networks: &mut Vec<String>,
) {
    if depth > 6 {
        return;
    }
    match val {
        JsonValue::Array(arr) => {
            for item in arr.iter().take(6) {
                collect_json_proto_network_hints(item, parent_key, depth + 1, protocols, networks);
            }
        }
        JsonValue::Object(map) => {
            for (k, v) in map {
                let kl = k.to_ascii_lowercase();
                if kl == "protocol"
                    || (kl == "type"
                        && (map.contains_key("server") || map.contains_key("server_port")))
                {
                    if let Some(sv) = v.as_str().map(str::trim) {
                        if is_safe_schema_token(sv)
                            && !protocols.iter().any(|x| x == sv)
                            && protocols.len() < 6
                        {
                            protocols.push(sv.to_string());
                        }
                    }
                } else if kl == "network" || (kl == "type" && parent_key == "transport") {
                    if let Some(sv) = v.as_str().map(str::trim) {
                        if is_safe_schema_token(sv)
                            && !networks.iter().any(|x| x == sv)
                            && networks.len() < 6
                        {
                            networks.push(sv.to_string());
                        }
                    }
                }

                if v.is_object() || v.is_array() {
                    collect_json_proto_network_hints(v, &kl, depth + 1, protocols, networks);
                } else if matches!(
                    kl.as_str(),
                    "config" | "xray" | "profile" | "xrayconfig" | "data"
                ) {
                    if let Some(raw_s) = v.as_str() {
                        let st = raw_s.trim();
                        if st.starts_with('{') || st.starts_with('[') {
                            if let Ok(parsed) = serde_json::from_str::<JsonValue>(st) {
                                collect_json_proto_network_hints(
                                    &parsed,
                                    &kl,
                                    depth + 1,
                                    protocols,
                                    networks,
                                );
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn describe_json_schema(val: &JsonValue) -> String {
    match val {
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                return "JSON-массив (0 эл.)".to_string();
            }
            let first = &arr[0];
            let first_keys = match first {
                JsonValue::Object(map) => {
                    let ks: Vec<&str> = map.keys().map(String::as_str).take(10).collect();
                    format!("ключи[0]: {}", ks.join(", "))
                }
                JsonValue::String(_) => "тип[0]: строка".to_string(),
                JsonValue::Array(_) => "тип[0]: массив".to_string(),
                _ => "тип[0]: примитив".to_string(),
            };
            let mut protocols = Vec::new();
            let mut networks = Vec::new();
            collect_json_proto_network_hints(first, "", 0, &mut protocols, &mut networks);

            let mut parts = vec![format!("эл.: {}", arr.len()), first_keys];
            if !protocols.is_empty() {
                parts.push(format!("protocol: {}", protocols.join(", ")));
            }
            if !networks.is_empty() {
                parts.push(format!("network: {}", networks.join(", ")));
            }
            format!("JSON-массив ({})", parts.join("; "))
        }
        JsonValue::Object(map) => {
            let ks: Vec<&str> = map.keys().map(String::as_str).take(10).collect();
            let mut protocols = Vec::new();
            let mut networks = Vec::new();
            collect_json_proto_network_hints(val, "", 0, &mut protocols, &mut networks);
            let mut parts = vec![format!("ключи: {}", ks.join(", "))];
            if !protocols.is_empty() {
                parts.push(format!("protocol: {}", protocols.join(", ")));
            }
            if !networks.is_empty() {
                parts.push(format!("network: {}", networks.join(", ")));
            }
            format!("JSON-объект ({})", parts.join("; "))
        }
        _ => "JSON".to_string(),
    }
}

fn classify_text_format(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        return "пустой ответ".to_string();
    }
    if looks_like_html(t) {
        return "HTML".to_string();
    }
    if t.starts_with('[') || t.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<JsonValue>(t) {
            return describe_json_schema(&val);
        }
    }
    if parse_ndjson_values(t).is_some() {
        return "NDJSON".to_string();
    }
    if let Ok(yaml) = serde_yaml::from_str::<YamlValue>(t) {
        if yaml.as_mapping().is_some() {
            return "YAML".to_string();
        }
    }
    format!("текст: «{}»", redact_preview(t, 40))
}

fn diagnose_body_format(cleaned: &str, decoded_b64: Option<&str>) -> String {
    let base = classify_text_format(cleaned);
    if !base.starts_with("текст:") {
        return base;
    }
    if let Some(dec) = decoded_b64 {
        let inner = classify_text_format(dec);
        if inner.starts_with("текст:") {
            return "Base64".to_string();
        }
        return format!("Base64 → {}", inner);
    }
    base
}

enum ParseBodyOutcome {
    Nodes(Vec<ImportedProxy>),
    Encrypted,
    Empty { format_hint: String },
}

fn try_parse_plain_formats(body: &str) -> (Option<Vec<ImportedProxy>>, Option<String>) {
    let (json_nodes, json_skip_info) = parse_json_outbounds(body);
    if let Some(nodes) = json_nodes {
        return (Some(deduplicate_node_names(nodes)), None);
    }
    if let Some(nodes) = parse_clash_yaml(body) {
        return (Some(deduplicate_node_names(nodes)), None);
    }
    if let Some(awg) = parse_amneziawg_conf(body) {
        return (Some(vec![awg]), None);
    }
    let uris: Vec<ImportedProxy> = body.lines().filter_map(parse_uri_line).collect();
    if !uris.is_empty() {
        return (Some(deduplicate_node_names(uris)), None);
    }
    (None, json_skip_info)
}

fn parse_subscription_body_detailed(raw_body: &str, meta: &mut SubscriptionMeta) -> ParseBodyOutcome {
    let cleaned = strip_leading_hash_metadata(raw_body, meta);

    if body_looks_encrypted(&cleaned) {
        return ParseBodyOutcome::Encrypted;
    }

    let (plain_nodes, plain_skip_info) = try_parse_plain_formats(&cleaned);
    if let Some(nodes) = plain_nodes {
        return ParseBodyOutcome::Nodes(nodes);
    }

    let decoded_cleaned = decode_base64_utf8(&cleaned).map(|decoded| {
        let stripped = strip_leading_hash_metadata(&decoded, meta);
        stripped
    });

    let mut b64_skip_info = None;
    if let Some(ref dec) = decoded_cleaned {
        if body_looks_encrypted(dec) {
            return ParseBodyOutcome::Encrypted;
        }
        let (dec_nodes, dec_skip) = try_parse_plain_formats(dec);
        if let Some(nodes) = dec_nodes {
            return ParseBodyOutcome::Nodes(nodes);
        }
        b64_skip_info = dec_skip;
    }

    let mut format_hint = diagnose_body_format(&cleaned, decoded_cleaned.as_deref());
    if let Some(extra) = plain_skip_info.or(b64_skip_info) {
        format_hint = format!("{}; {}", format_hint, extra);
    }

    ParseBodyOutcome::Empty { format_hint }
}

pub fn parse_subscription_body(raw_body: &str, meta: &mut SubscriptionMeta) -> Vec<ImportedProxy> {
    match parse_subscription_body_detailed(raw_body, meta) {
        ParseBodyOutcome::Nodes(nodes) => nodes,
        ParseBodyOutcome::Encrypted | ParseBodyOutcome::Empty { .. } => Vec::new(),
    }
}

fn deduplicate_node_names(mut nodes: Vec<ImportedProxy>) -> Vec<ImportedProxy> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut used: HashSet<String> = HashSet::new();

    for node in &mut nodes {
        let base = node.name.clone();
        let mut candidate = base.clone();
        if used.contains(&candidate) {
            let count = seen.entry(base.clone()).or_insert(1);
            loop {
                *count += 1;
                candidate = format!("{} ({})", base, *count);
                if !used.contains(&candidate) {
                    break;
                }
            }
        } else {
            seen.entry(base).or_insert(1);
        }
        used.insert(candidate.clone());
        node.name = candidate.clone();
        if let Some(obj) = node.mihomo_config.as_object_mut() {
            obj.insert("name".to_string(), JsonValue::String(candidate));
        }
    }
    nodes
}

const USER_AGENT_CHAIN: &[&str] = &[
    "clash-verge/v2.0",
    "v2RayTun/3.12.0",
    "Happ/4.0.1",
    "v2rayN/7.12",
];

const RATE_LIMIT_MSG: &str = "Сервер временно ограничил частоту запросов (HTTP 429) — подождите минуту и повторите или выберите нужный клиент вручную";

pub fn resolve_ua_chain(mode: Option<&str>) -> (&'static [&'static str], bool) {
    let norm = mode.unwrap_or("").trim().to_ascii_lowercase();
    match norm.as_str() {
        "clash" | "clash-verge" | "clash-verge/v2.0" | "mihomo" => {
            (&["clash-verge/v2.0"], true)
        }
        "v2raytun" | "v2raytun/3.12.0" => (&["v2RayTun/3.12.0"], true),
        "happ" | "happ/4.0.1" | "happ/2.4.0" => (&["Happ/4.0.1"], true),
        "v2rayn" | "v2rayn/7.12" => (&["v2rayN/7.12"], true),
        _ => (USER_AGENT_CHAIN, false),
    }
}

fn looks_like_html(body: &str) -> bool {
    let trimmed = body.trim_start().to_ascii_lowercase();
    trimmed.starts_with("<!doctype html") || trimmed.starts_with("<html")
}

fn body_looks_encrypted(body: &str) -> bool {
    let lower = body.trim().to_ascii_lowercase();
    lower.starts_with("happ://crypt")
        || lower.starts_with("v2raytun://crypt")
        || lower.lines().any(|line| {
            let l = line.trim().to_ascii_lowercase();
            l.starts_with("happ://crypt") || l.starts_with("v2raytun://crypt")
        })
        || lower.contains("happ://crypt4/")
        || lower.contains("happ://crypt5/")
}

enum AttemptOutcome {
    Success(SubscriptionMeta, Vec<ImportedProxy>),
    RateLimited {
        retry_after_secs: Option<u64>,
        ua: String,
    },
    Rejected {
        reason: String,
        encrypted: bool,
        retry_without_hwid: bool,
    },
    NetworkError(String),
}

async fn try_single_subscription_request(
    client: &reqwest::Client,
    url: &str,
    ua: &str,
    hwid: Option<&str>,
) -> AttemptOutcome {
    let mut req = client
        .get(url)
        .header("User-Agent", ua)
        .header("x-device-os", "Android")
        .header("x-ver-os", "15")
        .header("x-device-model", "Android");

    if let Some(id) = hwid {
        req = req.header("x-hwid", id);
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return AttemptOutcome::NetworkError(format!("Сетевая ошибка ({}): {}", ua, e));
        }
    };

    if resp.headers().get("encrypt-tag").is_some() {
        return AttemptOutcome::Rejected {
            reason: format!("шифрование encrypt-tag (UA: {})", ua),
            encrypted: true,
            retry_without_hwid: false,
        };
    }

    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let retry_after_secs = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        return AttemptOutcome::RateLimited {
            retry_after_secs,
            ua: ua.to_string(),
        };
    }

    if !resp.status().is_success() {
        let status = resp.status();
        let retry_without_hwid =
            hwid.is_some() && matches!(status.as_u16(), 400 | 401 | 403 | 422);
        return AttemptOutcome::Rejected {
            reason: format!("HTTP {} (UA: {})", status, ua),
            encrypted: false,
            retry_without_hwid,
        };
    }

    let mut meta = SubscriptionMeta {
        title: Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|s| s.to_string()))
            .unwrap_or_else(|| "Подписка".to_string()),
        upload: None,
        download: None,
        total: None,
        expire: None,
        update_interval_hours: None,
        update_always: false,
        support_url: None,
        announce: None,
        announce_color: None,
    };

    for (name, value) in resp.headers() {
        if let Ok(v) = value.to_str() {
            parse_meta_kv(name.as_str(), v, &mut meta);
        }
    }

    let text = match resp.text().await {
        Ok(t) => t,
        Err(e) => {
            return AttemptOutcome::Rejected {
                reason: format!("ошибка чтения ответа (UA: {}): {}", ua, e),
                encrypted: false,
                retry_without_hwid: false,
            };
        }
    };

    if text.trim().is_empty() {
        return AttemptOutcome::Rejected {
            reason: format!("пустой ответ (UA: {})", ua),
            encrypted: false,
            retry_without_hwid: hwid.is_some(),
        };
    }

    if looks_like_html(&text) {
        return AttemptOutcome::Rejected {
            reason: format!("сервер вернул HTML (UA: {}, формат: HTML)", ua),
            encrypted: false,
            retry_without_hwid: false,
        };
    }

    match parse_subscription_body_detailed(&text, &mut meta) {
        ParseBodyOutcome::Nodes(proxies) => AttemptOutcome::Success(meta, proxies),
        ParseBodyOutcome::Encrypted => AttemptOutcome::Rejected {
            reason: format!("зашифрованный ответ happ://crypt (UA: {})", ua),
            encrypted: true,
            retry_without_hwid: false,
        },
        ParseBodyOutcome::Empty { format_hint } => AttemptOutcome::Rejected {
            reason: format!(
                "найдено 0 поддерживаемых узлов (UA: {}, формат: {})",
                ua, format_hint
            ),
            encrypted: false,
            retry_without_hwid: false,
        },
    }
}

struct ChainFailure {
    reasons: Vec<String>,
    all_encrypted: bool,
    all_network_errors: bool,
    rate_limited: Option<String>,
}

async fn run_ua_chain(
    client: &reqwest::Client,
    url: &str,
    hwid: Option<&str>,
    ua_list: &[&str],
    single_mode: bool,
) -> Result<(SubscriptionMeta, Vec<ImportedProxy>), ChainFailure> {
    let mut reasons: Vec<String> = Vec::new();
    let mut encrypted_hits = 0usize;
    let mut total_http_responses = 0usize;
    let mut all_network_errors = true;

    for (idx, &ua) in ua_list.iter().enumerate() {
        if idx > 0 {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }

        let mut outcome = try_single_subscription_request(client, url, ua, hwid).await;

        if let AttemptOutcome::RateLimited {
            retry_after_secs: Some(secs),
            ..
        } = &outcome
        {
            if (1..=5).contains(secs) {
                tokio::time::sleep(Duration::from_secs(*secs)).await;
                outcome = try_single_subscription_request(client, url, ua, hwid).await;
            }
        }

        match outcome {
            AttemptOutcome::Success(meta, proxies) => return Ok((meta, proxies)),
            AttemptOutcome::RateLimited { ua: rl_ua, .. } => {
                return Err(ChainFailure {
                    reasons,
                    all_encrypted: false,
                    all_network_errors: false,
                    rate_limited: Some(format!("{} (UA: {})", RATE_LIMIT_MSG, rl_ua)),
                });
            }
            AttemptOutcome::NetworkError(err) => {
                reasons.push(err);
                // Fast-fail direct pass on initial connection/TLS failure so local proxy fallback runs quickly
                if reasons.len() == 1 {
                    break;
                }
            }
            AttemptOutcome::Rejected {
                reason,
                encrypted,
                retry_without_hwid,
            } => {
                all_network_errors = false;
                total_http_responses += 1;
                if encrypted {
                    encrypted_hits += 1;
                }
                reasons.push(reason);

                if retry_without_hwid && !single_mode {
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    match try_single_subscription_request(client, url, ua, None).await {
                        AttemptOutcome::Success(meta, proxies) => return Ok((meta, proxies)),
                        AttemptOutcome::RateLimited { ua: rl_ua, .. } => {
                            return Err(ChainFailure {
                                reasons,
                                all_encrypted: false,
                                all_network_errors: false,
                                rate_limited: Some(format!("{} (UA: {})", RATE_LIMIT_MSG, rl_ua)),
                            });
                        }
                        AttemptOutcome::NetworkError(err) => reasons.push(err),
                        AttemptOutcome::Rejected {
                            reason: r2,
                            encrypted: enc2,
                            ..
                        } => {
                            total_http_responses += 1;
                            if enc2 {
                                encrypted_hits += 1;
                            }
                            reasons.push(format!("{} [без X-HWID]", r2));
                        }
                    }
                }
            }
        }
    }

    let all_encrypted = total_http_responses > 0 && encrypted_hits == total_http_responses;
    Err(ChainFailure {
        reasons,
        all_encrypted,
        all_network_errors,
        rate_limited: None,
    })
}

async fn fetch_and_parse_subscription_http(
    url: &str,
    hwid: Option<&str>,
    user_agent_mode: Option<&str>,
    active_mixed_port: Option<u16>,
) -> Result<(SubscriptionMeta, Vec<ImportedProxy>), String> {
    let (ua_list, single_mode) = resolve_ua_chain(user_agent_mode);

    let direct_client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("Ошибка создания HTTP-клиента: {}", e))?;

    let direct_fail = match run_ua_chain(&direct_client, url, hwid, ua_list, single_mode).await {
        Ok(res) => return Ok(res),
        Err(fail) => fail,
    };

    if let Some(rl_msg) = direct_fail.rate_limited {
        return Err(rl_msg);
    }

    let mut reasons = direct_fail.reasons;
    let mut all_encrypted = direct_fail.all_encrypted;

    // If direct TCP/TLS failed (e.g. blocked subscription domain) and mihomo is running, retry via local mixed-port
    if direct_fail.all_network_errors {
        if let Some(port) = active_mixed_port {
            let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{}", port))
                .map_err(|e| format!("Ошибка локального прокси 127.0.0.1:{}: {}", port, e))?;
            let proxy_client = reqwest::Client::builder()
                .proxy(proxy)
                .timeout(Duration::from_secs(15))
                .build()
                .map_err(|e| format!("Ошибка HTTP-клиента через прокси: {}", e))?;

            match run_ua_chain(&proxy_client, url, hwid, ua_list, single_mode).await {
                Ok(res) => return Ok(res),
                Err(proxy_fail) => {
                    if let Some(rl_msg) = proxy_fail.rate_limited {
                        return Err(rl_msg);
                    }
                    reasons.push(format!("Повтор через 127.0.0.1:{}", port));
                    reasons.extend(proxy_fail.reasons);
                    all_encrypted = proxy_fail.all_encrypted;
                }
            }
        }
    }

    let summary = reasons
        .into_iter()
        .take(6)
        .collect::<Vec<_>>()
        .join("; ");

    if all_encrypted {
        Err(format!("{} ({})", ENCRYPTED_MSG, summary))
    } else {
        Err(format!("Не удалось загрузить подписку: {}", summary))
    }
}

pub async fn import_subscription_flow(
    app_data_dir: &Path,
    raw_input: String,
    options: ImportOptions,
    active_mixed_port: Option<u16>,
) -> Result<SubscriptionProfile, String> {
    let unwrapped = unwrap_deeplink(&raw_input)?;
    let trimmed = unwrapped.trim();
    if trimmed.is_empty() {
        return Err("Вставьте ссылку подписки, ключ или конфиг для импорта".to_string());
    }

    let is_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let (meta, proxies) = if is_url {
        let hwid = if options.send_hwid {
            Some(
                options
                    .hwid
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| get_or_create_hwid(app_data_dir)),
            )
        } else {
            None
        };
        fetch_and_parse_subscription_http(
            trimmed,
            hwid.as_deref(),
            options.user_agent_mode.as_deref(),
            active_mixed_port,
        )
        .await?
    } else {
        let mut local_meta = SubscriptionMeta {
            title: "Локальный импорт".to_string(),
            upload: None,
            download: None,
            total: None,
            expire: None,
            update_interval_hours: None,
            update_always: false,
            support_url: None,
            announce: None,
            announce_color: None,
        };
        match parse_subscription_body_detailed(trimmed, &mut local_meta) {
            ParseBodyOutcome::Nodes(parsed) => (local_meta, parsed),
            ParseBodyOutcome::Encrypted => return Err(ENCRYPTED_MSG.to_string()),
            ParseBodyOutcome::Empty { format_hint } => {
                return Err(format!(
                    "В источнике не найдено ни одного поддерживаемого рабочего узла (формат: {})",
                    format_hint
                ));
            }
        }
    };

    let mut store = load_profiles(app_data_dir);
    // Replace existing profile with same URL if updating
    let existing_id = if is_url {
        store
            .profiles
            .iter()
            .find(|p| p.is_url && p.source == trimmed)
            .map(|p| p.id.clone())
    } else {
        None
    };

    let profile = SubscriptionProfile {
        id: existing_id.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()),
        source: if is_url {
            trimmed.to_string()
        } else {
            format!("manual://{}", proxies[0].name)
        },
        is_url,
        meta,
        proxies,
        updated_at: now_unix_secs(),
    };

    store.profiles.retain(|p| p.id != profile.id);
    store.profiles.insert(0, profile.clone());
    save_profiles(app_data_dir, &store)?;

    Ok(profile)
}

pub fn yaml_value_from_json(val: &JsonValue) -> Option<YamlValue> {
    serde_yaml::to_value(val).ok()
}
