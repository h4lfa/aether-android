use crate::importer::{self, ImportedProxy};
use crate::route_finder;
use crate::rules_mrs;
use crate::warp;
use serde::{Deserialize, Serialize};
use serde_yaml::Value as YamlValue;
use std::collections::HashMap;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

pub const CATEGORY_GROUPS: &[(&str, &str)] = &[
    ("AI", "PROXY"),
    ("YouTube", "PROXY"),
    ("Discord", "PROXY"),
    ("Telegram", "PROXY"),
    ("Meta", "PROXY"),
    ("Twitch", "PROXY"),
    ("Игры", "PROXY"),
    ("Геоблок", "PROXY"),
    ("Сервисы РФ", "DIRECT"),
    ("Torrent", "DIRECT"),
    ("Всё остальное", "DIRECT"),
];

pub const AI_DOMAINS: &[&str] = &[
    // Google / Gemini
    "gemini.google.com",
    "aistudio.google.com",
    "generativelanguage.googleapis.com",
    "alkalimakersuite-pa.clients6.google.com",
    "robinfrontend-pa.googleapis.com",
    "waa-pa.clients6.google.com",
    "proactivebackend-pa.clients6.google.com",
    "proactivebackend-pa.googleapis.com",
    "geller-pa.googleapis.com",
    "makersuite.google.com",
    "notebooklm.google.com",
    "labs.google",
    "deepmind.com",
    "deepmind.google",
    // OpenAI / ChatGPT
    "openai.com",
    "chatgpt.com",
    "oaistatic.com",
    "oaiusercontent.com",
    "chatgpt.livekit.cloud",
    "auth.openai.com",
    "auth0.openai.com",
    "sora.com",
    // Claude / Grok / Perplexity / Captcha
    "anthropic.com",
    "claude.ai",
    "claude.com",
    "x.ai",
    "grok.com",
    "perplexity.ai",
    "challenges.cloudflare.com",
    // Other AI services
    "cursor.sh",
    "cursor.com",
    "copilot.github.com",
    "githubcopilot.com",
    "poe.com",
    "mistral.ai",
    "huggingface.co",
    "midjourney.com",
];

pub const DEFAULT_MIXED_PORT: u16 = 7892;
pub const DEFAULT_CONTROLLER_PORT: u16 = 9090;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreConfigOptions {
    pub routing_mode: String,
    pub proxy_mode: String,
    pub block_quic: bool,
    pub ipv6: bool,
    pub doh_url: String,
    #[serde(default)]
    pub smart_dns_ai_enabled: bool,
    #[serde(default = "default_smart_dns_ai_url")]
    pub smart_dns_ai_url: String,
    pub local_proxy_enabled: bool,
    pub local_proxy_port: u16,
    #[serde(default)]
    pub disallowed_apps: Vec<String>,
}

fn default_smart_dns_ai_url() -> String {
    "https://dns.dns-ai.ru/dns-query".to_string()
}

impl Default for CoreConfigOptions {
    fn default() -> Self {
        Self {
            routing_mode: "rule".to_string(),
            proxy_mode: "vpn".to_string(),
            block_quic: false,
            ipv6: false,
            doh_url: "https://1.1.1.1/dns-query".to_string(),
            smart_dns_ai_enabled: false,
            smart_dns_ai_url: default_smart_dns_ai_url(),
            local_proxy_enabled: false,
            local_proxy_port: 10810,
            disallowed_apps: Vec::new(),
        }
    }
}

pub fn load_core_options(app_data_dir: &Path) -> CoreConfigOptions {
    let path = app_data_dir.join("core_options.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<CoreConfigOptions>(&raw) {
            return parsed;
        }
    }
    CoreConfigOptions::default()
}

pub fn save_core_options(
    app_data_dir: &Path,
    options: &CoreConfigOptions,
) -> Result<(), String> {
    fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Не удалось создать каталог данных: {}", e))?;
    let path = app_data_dir.join("core_options.json");
    let json = serde_json::to_string_pretty(options)
        .map_err(|e| format!("Ошибка сериализации core_options: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Ошибка записи core_options.json: {}", e))
}

/// Normalizes user-entered or preset DNS into a valid mihomo entry (IPv4, DoH, DoT, DoQ).
/// Automatically strips RFC 8484 `{?dns}` template suffixes and surrounding whitespace.
/// Bare hostnames such as `dns.dns-ai.ru` are normalized to `https://dns.dns-ai.ru/dns-query`.
pub fn normalize_dns_entry(raw: &str) -> Result<String, String> {
    let cleaned = raw
        .trim()
        .replace("{?dns}", "")
        .replace("{?DNS}", "");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err("Адрес DNS не может быть пустым".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\'') {
        return Err("Адрес DNS содержит пробелы или недопустимые символы".to_string());
    }

    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "cloudflare" => return Ok("https://1.1.1.1/dns-query".to_string()),
        "google" => return Ok("https://dns.google/dns-query".to_string()),
        "quad9" => return Ok("https://dns.quad9.net/dns-query".to_string()),
        "dns.dns-ai.ru" => return Ok("https://dns.dns-ai.ru/dns-query".to_string()),
        "dns.comss.one" => return Ok("https://dns.comss.one/dns-query".to_string()),
        "dns.malw.link" => return Ok("https://dns.malw.link/dns-query".to_string()),
        "geohide.ru" => return Ok("https://geohide.ru/dns-query".to_string()),
        _ => {}
    }

    if lower.starts_with("https://") || lower.starts_with("tls://") || lower.starts_with("quic://") {
        let rest = trimmed
            .split_once("://")
            .map(|(_, r)| r)
            .unwrap_or("");
        let host = rest.split('/').next().unwrap_or("");
        if host.is_empty() || (!host.contains('.') && !host.contains(':')) {
            return Err("Укажите корректный хост DNS-сервера".to_string());
        }
        return Ok(trimmed.to_string());
    }

    if trimmed.contains("://") {
        return Err("Поддерживаются только IPv4, https:// (DoH), tls:// (DoT) или quic:// (DoQ)".to_string());
    }

    if trimmed.parse::<std::net::Ipv4Addr>().is_ok() {
        return Ok(trimmed.to_string());
    }

    // Bare domain / host[:port] without scheme -> normalize to DoH
    let host_only = trimmed.split('/').next().unwrap_or("");
    let valid_host = !host_only.is_empty()
        && host_only.contains('.')
        && !host_only.starts_with('.')
        && !host_only.ends_with('.')
        && host_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));

    if !valid_host {
        return Err("Некорректный формат DNS (введите IPv4, домен, https://, tls:// или quic://)".to_string());
    }

    if trimmed.contains('/') {
        Ok(format!("https://{}", trimmed))
    } else {
        Ok(format!("https://{}/dns-query", trimmed))
    }
}

#[derive(Debug, Clone)]
pub struct GeneratedConfig {
    pub config_path: PathBuf,
    pub yaml_content: String,
    pub md5_hex: String,
    pub mixed_port: u16,
    pub controller_port: u16,
}

pub fn load_category_choices(app_data_dir: &Path) -> HashMap<String, String> {
    let path = app_data_dir.join("category_choices.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&raw) {
            return map;
        }
    }
    HashMap::new()
}

pub fn save_category_choices(
    app_data_dir: &Path,
    choices: &HashMap<String, String>,
) -> Result<(), String> {
    fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Не удалось создать каталог данных: {}", e))?;
    let path = app_data_dir.join("category_choices.json");
    let json = serde_json::to_string_pretty(choices)
        .map_err(|e| format!("Ошибка сериализации category_choices: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Ошибка записи category_choices.json: {}", e))
}

pub fn find_available_port(preferred: u16, avoid: Option<u16>) -> u16 {
    if Some(preferred) != avoid && TcpListener::bind(("127.0.0.1", preferred)).is_ok() {
        return preferred;
    }
    for offset in 1..200u16 {
        let candidate = preferred.saturating_add(offset);
        if Some(candidate) != avoid && TcpListener::bind(("127.0.0.1", candidate)).is_ok() {
            return candidate;
        }
    }
    if let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) {
        if let Ok(addr) = listener.local_addr() {
            return addr.port();
        }
    }
    preferred
}

fn sanitize_mode(raw: &str) -> &'static str {
    match raw {
        "global" => "global",
        "direct" => "direct",
        _ => "rule",
    }
}

fn yaml_escape(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn collect_all_imported_proxies(app_data_dir: &Path) -> Vec<ImportedProxy> {
    let store = importer::load_profiles(app_data_dir);
    let mut all = Vec::new();
    let mut seen_names = std::collections::HashSet::new();
    for profile in store.profiles {
        for mut proxy in profile.proxies {
            if seen_names.contains(&proxy.name) {
                let mut idx = 2usize;
                loop {
                    let cand = format!("{} [{}]", proxy.name, idx);
                    if !seen_names.contains(&cand) {
                        proxy.name = cand.clone();
                        if let Some(obj) = proxy.mihomo_config.as_object_mut() {
                            obj.insert("name".to_string(), serde_json::Value::String(cand));
                        }
                        break;
                    }
                    idx += 1;
                }
            }
            seen_names.insert(proxy.name.clone());
            all.push(proxy);
        }
    }
    all
}

fn build_proxies_yaml(
    app_data_dir: &Path,
    imported: &[ImportedProxy],
    options: &CoreConfigOptions,
) -> (String, Vec<String>, Option<warp::WarpMihomoBundle>) {
    let mut yaml_nodes: Vec<YamlValue> = Vec::new();
    let mut node_names: Vec<String> = Vec::new();
    let mut warp_bundle: Option<warp::WarpMihomoBundle> = None;

    let warp_settings = warp::load_warp_settings(app_data_dir);
    if warp_settings.enabled {
        let warp_state = warp::load_warp_state(app_data_dir);
        if let Ok(bundle) = warp::build_warp_mihomo_proxies(&warp_state, &warp_settings) {
            for (warp_name, warp_json) in &bundle.proxies {
                if let Some(yv) = importer::yaml_value_from_json(warp_json) {
                    yaml_nodes.push(yv);
                    node_names.push(warp_name.clone());
                }
            }
            warp_bundle = Some(bundle);
        }
    }

    if options.local_proxy_enabled {
        let mut lp = serde_json::Map::new();
        lp.insert("name".into(), serde_json::Value::String("LOCAL-PROXY".into()));
        lp.insert("type".into(), serde_json::Value::String("socks5".into()));
        lp.insert("server".into(), serde_json::Value::String("127.0.0.1".into()));
        lp.insert(
            "port".into(),
            serde_json::Value::Number(options.local_proxy_port.into()),
        );
        lp.insert("udp".into(), serde_json::Value::Bool(true));
        if let Some(yv) = importer::yaml_value_from_json(&serde_json::Value::Object(lp)) {
            yaml_nodes.push(yv);
            node_names.push("LOCAL-PROXY".to_string());
        }
    }

    for item in imported {
        if let Some(yv) = importer::yaml_value_from_json(&item.mihomo_config) {
            yaml_nodes.push(yv);
            node_names.push(item.name.clone());
        }
    }

    if yaml_nodes.is_empty() {
        return ("proxies: []\n".to_string(), node_names, warp_bundle);
    }

    let mut root = serde_yaml::Mapping::new();
    root.insert(
        YamlValue::String("proxies".to_string()),
        YamlValue::Sequence(yaml_nodes),
    );
    let rendered = serde_yaml::to_string(&root).unwrap_or_else(|_| "proxies: []\n".to_string());
    (rendered, node_names, warp_bundle)
}

fn ordered_members(
    preferred: Option<&str>,
    base_candidates: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(pref) = preferred {
        if base_candidates.iter().any(|c| c == pref) {
            out.push(pref.to_string());
        }
    }
    for cand in base_candidates {
        if !out.iter().any(|x| x == cand) {
            out.push(cand.clone());
        }
    }
    out
}

fn build_groups_yaml(
    node_names: &[String],
    warp_bundle: Option<&warp::WarpMihomoBundle>,
    choices: &HashMap<String, String>,
) -> String {
    let mut proxy_candidates: Vec<String> = Vec::new();
    if let Some(wb) = warp_bundle {
        if !proxy_candidates.iter().any(|c| c == &wb.primary_target) {
            proxy_candidates.push(wb.primary_target.clone());
        }
        if wb.has_fallback_group && !proxy_candidates.iter().any(|c| c == "WARP") {
            proxy_candidates.push("WARP".to_string());
        }
    }
    for n in node_names {
        if !proxy_candidates.iter().any(|c| c == n) {
            proxy_candidates.push(n.clone());
        }
    }
    proxy_candidates.push("DIRECT".to_string());

    let mut groups_seq = serde_yaml::Sequence::new();

    // Primary PROXY group
    let proxy_members = ordered_members(choices.get("PROXY").map(String::as_str), &proxy_candidates);
    let mut main_group = serde_yaml::Mapping::new();
    main_group.insert(YamlValue::String("name".into()), YamlValue::String("PROXY".into()));
    main_group.insert(YamlValue::String("type".into()), YamlValue::String("select".into()));
    main_group.insert(
        YamlValue::String("proxies".into()),
        YamlValue::Sequence(proxy_members.into_iter().map(YamlValue::String).collect()),
    );
    groups_seq.push(YamlValue::Mapping(main_group));

    // Automatic WARP fallback group: WARP-H2 -> WARP-QUIC
    let has_warp_fallback = warp_bundle.map(|wb| wb.has_fallback_group).unwrap_or(false);
    if has_warp_fallback {
        let mut warp_fb = serde_yaml::Mapping::new();
        warp_fb.insert(YamlValue::String("name".into()), YamlValue::String("WARP".into()));
        warp_fb.insert(
            YamlValue::String("type".into()),
            YamlValue::String("fallback".into()),
        );
        warp_fb.insert(
            YamlValue::String("url".into()),
            YamlValue::String("http://www.gstatic.com/generate_204".into()),
        );
        warp_fb.insert(YamlValue::String("interval".into()), YamlValue::Number(60.into()));
        warp_fb.insert(
            YamlValue::String("proxies".into()),
            YamlValue::Sequence(vec![
                YamlValue::String("WARP-H2".into()),
                YamlValue::String("WARP-QUIC".into()),
            ]),
        );
        groups_seq.push(YamlValue::Mapping(warp_fb));
    }

    // 11 category groups
    for (cat_name, default_target) in CATEGORY_GROUPS {
        let mut candidates = Vec::new();
        if *default_target == "DIRECT" {
            candidates.push("DIRECT".to_string());
            candidates.push("PROXY".to_string());
        } else {
            candidates.push("PROXY".to_string());
            candidates.push("DIRECT".to_string());
        }
        if has_warp_fallback && !candidates.iter().any(|c| c == "WARP") {
            candidates.push("WARP".to_string());
        }
        for n in node_names {
            if !candidates.iter().any(|c| c == n) {
                candidates.push(n.clone());
            }
        }
        let ordered = ordered_members(choices.get(*cat_name).map(String::as_str), &candidates);

        let mut g = serde_yaml::Mapping::new();
        g.insert(
            YamlValue::String("name".into()),
            YamlValue::String((*cat_name).to_string()),
        );
        g.insert(YamlValue::String("type".into()), YamlValue::String("select".into()));
        g.insert(
            YamlValue::String("proxies".into()),
            YamlValue::Sequence(ordered.into_iter().map(YamlValue::String).collect()),
        );
        groups_seq.push(YamlValue::Mapping(g));
    }

    let mut root = serde_yaml::Mapping::new();
    root.insert(
        YamlValue::String("proxy-groups".into()),
        YamlValue::Sequence(groups_seq),
    );
    serde_yaml::to_string(&root).unwrap_or_default()
}

fn add_mrs_or_fallback(
    app_data_dir: &Path,
    providers: &mut Vec<(String, String)>,
    rules: &mut Vec<String>,
    mrs_name: &str,
    group: &str,
    fallback_suffixes: &[&str],
) {
    if rules_mrs::has_valid_mrs(app_data_dir, mrs_name) {
        providers.push((mrs_name.to_string(), format!("./rules/{}.mrs", mrs_name)));
        rules.push(format!("  - RULE-SET,{},{}", mrs_name, group));
    } else {
        for suf in fallback_suffixes {
            rules.push(format!("  - DOMAIN-SUFFIX,{},{}", suf, group));
        }
    }
}

fn append_ru_rules(
    app_data_dir: &Path,
    providers: &mut Vec<(String, String)>,
    rules: &mut Vec<String>,
) {
    // RU services (default DIRECT) — right after LAN ranges
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "category-ru",
        "Сервисы РФ",
        &[
            "ru",
            "xn--p1ai",
            "su",
            "sberbank.ru",
            "tbank.ru",
            "tinkoff.ru",
            "vtb.ru",
            "alfabank.ru",
            "gosuslugi.ru",
            "vk.com",
            "vk.ru",
            "yandex.ru",
            "ya.ru",
            "ozon.ru",
            "wildberries.ru",
            "avito.ru",
        ],
    );
}

fn append_ai_rules(
    app_data_dir: &Path,
    providers: &mut Vec<(String, String)>,
    rules: &mut Vec<String>,
) {
    // Drop QUIC (UDP 443) for AI domains so browsers stay on TCP/TLS and never leak bare UDP IPs into WARP/MATCH
    let or_terms: Vec<String> = AI_DOMAINS
        .iter()
        .map(|dom| format!("(DOMAIN-SUFFIX,{})", dom))
        .collect();
    rules.push(format!(
        "  - AND,((NETWORK,UDP),(DST-PORT,443),(OR,({}))),REJECT-DROP",
        or_terms.join(",")
    ));

    // AI category strictly above YouTube / Google / Geoblock / PROXY
    if rules_mrs::has_valid_mrs(app_data_dir, "openai") {
        providers.push(("openai".to_string(), "./rules/openai.mrs".to_string()));
        rules.push("  - RULE-SET,openai,AI".to_string());
    }
    for suf in AI_DOMAINS {
        rules.push(format!("  - DOMAIN-SUFFIX,{},AI", suf));
    }
}

fn append_remaining_category_rules(
    app_data_dir: &Path,
    providers: &mut Vec<(String, String)>,
    rules: &mut Vec<String>,
) {
    // YouTube
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "youtube",
        "YouTube",
        &["youtube.com", "googlevideo.com", "ytimg.com", "youtu.be", "yt.be"],
    );

    // Discord (+ UDP voice support via domain & media)
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "discord",
        "Discord",
        &[
            "discord.com",
            "discord.gg",
            "discordapp.com",
            "discordapp.net",
            "discord.media",
            "discordstatus.com",
        ],
    );

    // Telegram domains + official DC IP ranges
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "telegram",
        "Telegram",
        &["t.me", "telegram.org", "telegram.me", "tdesktop.com", "telegra.ph"],
    );
    rules.push("  - IP-CIDR,91.108.0.0/16,Telegram,no-resolve".to_string());
    rules.push("  - IP-CIDR,149.154.160.0/20,Telegram,no-resolve".to_string());

    // Meta
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "meta",
        "Meta",
        &[
            "instagram.com",
            "cdninstagram.com",
            "facebook.com",
            "fbcdn.net",
            "threads.net",
            "whatsapp.com",
            "whatsapp.net",
        ],
    );

    // Twitch
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "twitch",
        "Twitch",
        &["twitch.tv", "ttvnw.net", "jtvnw.net", "twitchcdn.net"],
    );

    // Games
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "category-games",
        "Игры",
        &[
            "steampowered.com",
            "steamcommunity.com",
            "steamstatic.com",
            "epicgames.com",
            "riotgames.com",
            "ea.com",
            "battle.net",
            "blizzard.com",
        ],
    );

    // Geoblock
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "geolocation-!cn",
        "Геоблок",
        &[
            "notion.so",
            "notion.site",
            "spotify.com",
            "scdn.co",
            "x.com",
            "twitter.com",
            "twimg.com",
            "tiktok.com",
            "tiktokcdn.com",
            "netflix.com",
            "medium.com",
            "linkedin.com",
        ],
    );

    // Torrent
    add_mrs_or_fallback(
        app_data_dir,
        providers,
        rules,
        "category-bittorrent",
        "Torrent",
        &["rutracker.org", "nnmclub.to", "rutor.info", "nyaa.si"],
    );
}

pub fn build_and_write_config(
    app_data_dir: &Path,
    options: &CoreConfigOptions,
    secret: &str,
    preferred_mixed_port: Option<u16>,
    preferred_controller_port: Option<u16>,
    reuse_active_ports: bool,
) -> Result<GeneratedConfig, String> {
    fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Не удалось создать каталог данных {}: {}", app_data_dir.display(), e))?;

    let mixed_port = if reuse_active_ports {
        preferred_mixed_port.unwrap_or(DEFAULT_MIXED_PORT)
    } else {
        find_available_port(preferred_mixed_port.unwrap_or(DEFAULT_MIXED_PORT), None)
    };
    let controller_port = if reuse_active_ports {
        preferred_controller_port.unwrap_or(DEFAULT_CONTROLLER_PORT)
    } else {
        find_available_port(
            preferred_controller_port.unwrap_or(DEFAULT_CONTROLLER_PORT),
            Some(mixed_port),
        )
    };

    let mode = sanitize_mode(&options.routing_mode);

    let primary_doh = if options.doh_url.trim().is_empty() {
        "https://1.1.1.1/dns-query".to_string()
    } else {
        normalize_dns_entry(&options.doh_url)?
    };

    // Populate fake-ip-filter and sniffer.skip-domain ONLY when Smart DNS AI is explicitly enabled
    let smart_dns_target: Option<String> = if options.smart_dns_ai_enabled {
        Some(normalize_dns_entry(&options.smart_dns_ai_url)?)
    } else {
        None
    };

    let mut nameservers = vec![primary_doh.clone()];
    if primary_doh != "https://dns.google/dns-query" {
        nameservers.push("https://dns.google/dns-query".to_string());
    }
    let nameservers_yaml = nameservers
        .iter()
        .map(|s| format!("    - {}", yaml_escape(s)))
        .collect::<Vec<_>>()
        .join("\n");

    let mut policy_lines = vec![
        "    \"+.ru\": 77.88.8.8".to_string(),
        "    \"+.xn--p1ai\": 77.88.8.8".to_string(),
        "    \"+.su\": 77.88.8.8".to_string(),
    ];
    let mut fake_ip_filter_lines = vec![
        "    - \"*.lan\"".to_string(),
        "    - \"*.local\"".to_string(),
        "    - \"+.msftconnecttest.com\"".to_string(),
        "    - \"+.msftncsi.com\"".to_string(),
        "    - \"ntp.*\"".to_string(),
        "    - \"*.ntp.org\"".to_string(),
    ];

    let (direct_follow_policy_line, sniffer_skip_yaml) = if let Some(ref sdns) = smart_dns_target {
        let sdns_with_direct = if sdns.contains('#') {
            sdns.clone()
        } else {
            format!("{}#DIRECT", sdns)
        };
        let escaped_sdns = yaml_escape(&sdns_with_direct);
        for dom in AI_DOMAINS {
            policy_lines.push(format!("    \"+.{dom}\": [{escaped_sdns}]"));
            fake_ip_filter_lines.push(format!("    - \"+.{dom}\""));
        }
        let skip_list = AI_DOMAINS
            .iter()
            .map(|dom| format!("    - \"+.{dom}\""))
            .collect::<Vec<_>>()
            .join("\n");
        (
            "  direct-nameserver-follow-policy: true\n",
            format!("  skip-domain:\n{skip_list}\n"),
        )
    } else {
        ("", String::new())
    };
    let nameserver_policy_yaml = policy_lines.join("\n");
    let fake_ip_filter_yaml = fake_ip_filter_lines.join("\n");

    let imported = collect_all_imported_proxies(app_data_dir);
    let choices = load_category_choices(app_data_dir);
    let (proxies_yaml, node_names, warp_bundle) =
        build_proxies_yaml(app_data_dir, &imported, options);
    let groups_yaml = build_groups_yaml(&node_names, warp_bundle.as_ref(), &choices);

    let mut providers: Vec<(String, String)> = Vec::new();
    let mut rules_lines: Vec<String> = Vec::new();

    if options.block_quic {
        rules_lines.push("  - AND,((NETWORK,UDP),(DST-PORT,443)),REJECT".to_string());
    }

    // Local LAN ranges
    rules_lines.push("  - IP-CIDR,127.0.0.0/8,DIRECT,no-resolve".to_string());
    rules_lines.push("  - IP-CIDR,10.0.0.0/8,DIRECT,no-resolve".to_string());
    rules_lines.push("  - IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_string());
    rules_lines.push("  - IP-CIDR,192.168.0.0/16,DIRECT,no-resolve".to_string());

    // Priority 1: RU services (DIRECT) and AI (with AI QUIC UDP-443 guard strictly above YouTube/Geoblock)
    append_ru_rules(app_data_dir, &mut providers, &mut rules_lines);
    append_ai_rules(app_data_dir, &mut providers, &mut rules_lines);

    // User-pinned Smart Path Finder domains
    let has_warp_fb = warp_bundle
        .as_ref()
        .map(|wb| wb.has_fallback_group)
        .unwrap_or(false);
    for rule in route_finder::load_custom_rules(app_data_dir) {
        let valid_target = if rule.target == "DIRECT"
            || rule.target == "PROXY"
            || (rule.target == "WARP" && has_warp_fb)
            || node_names.iter().any(|n| n == &rule.target)
        {
            rule.target
        } else {
            "PROXY".to_string()
        };
        rules_lines.push(format!("  - DOMAIN-SUFFIX,{},{}", rule.domain, valid_target));
    }

    append_remaining_category_rules(app_data_dir, &mut providers, &mut rules_lines);
    rules_lines.push("  - MATCH,Всё остальное".to_string());

    let rule_providers_yaml = if providers.is_empty() {
        String::new()
    } else {
        let mut block = String::from("rule-providers:\n");
        for (name, path) in &providers {
            block.push_str(&format!(
                "  {name}:\n    type: file\n    behavior: domain\n    format: mrs\n    path: {path}\n"
            ));
        }
        block
    };

    let yaml_content = format!(
        r#"mixed-port: {mixed_port}
allow-lan: false
bind-address: 127.0.0.1
mode: {mode}
log-level: info
ipv6: {ipv6}
external-controller: 127.0.0.1:{controller_port}
secret: {secret_escaped}
unified-delay: true
tcp-concurrent: true

profile:
  store-selected: true
  store-fake-ip: true

dns:
  enable: true
  listen: 127.0.0.1:1053
  ipv6: {ipv6}
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  respect-rules: true
{direct_follow_policy_line}  default-nameserver:
    - 77.88.8.8
    - 1.1.1.1
  proxy-server-nameserver:
    - 77.88.8.8
    - 223.5.5.5
  direct-nameserver:
    - 77.88.8.8
    - 1.1.1.1
  nameserver:
{nameservers_yaml}
  nameserver-policy:
{nameserver_policy_yaml}
  fake-ip-filter:
{fake_ip_filter_yaml}

sniffer:
  enable: true
  force-dns-mapping: true
  parse-pure-ip: true
  override-destination: true
{sniffer_skip_yaml}  sniff:
    HTTP:
      ports: [80, 8080-8880]
      override-destination: true
    TLS:
      ports: [443, 8443]
    QUIC:
      ports: [443, 8443]

{proxies_yaml}
{groups_yaml}
{rule_providers_yaml}
rules:
{rules_yaml}
"#,
        mixed_port = mixed_port,
        mode = mode,
        ipv6 = options.ipv6,
        controller_port = controller_port,
        secret_escaped = yaml_escape(secret),
        direct_follow_policy_line = direct_follow_policy_line,
        nameservers_yaml = nameservers_yaml,
        nameserver_policy_yaml = nameserver_policy_yaml,
        fake_ip_filter_yaml = fake_ip_filter_yaml,
        sniffer_skip_yaml = sniffer_skip_yaml,
        proxies_yaml = proxies_yaml,
        groups_yaml = groups_yaml,
        rule_providers_yaml = rule_providers_yaml,
        rules_yaml = rules_lines.join("\n"),
    );

    let config_path = app_data_dir.join("config.yaml");
    fs::write(&config_path, &yaml_content)
        .map_err(|e| format!("Не удалось записать {}: {}", config_path.display(), e))?;

    let digest = md5::compute(yaml_content.as_bytes());
    let md5_hex = format!("{:x}", digest);

    Ok(GeneratedConfig {
        config_path,
        yaml_content,
        md5_hex,
        mixed_port,
        controller_port,
    })
}

pub fn load_or_create_controller_secret(app_data_dir: &Path) -> String {
    let secret_path = app_data_dir.join("controller_secret.txt");
    if let Ok(raw) = fs::read_to_string(&secret_path) {
        let trimmed = raw.trim();
        if trimmed.len() >= 16 && trimmed.len() <= 128 && trimmed.chars().all(|c| c.is_ascii_alphanumeric()) {
            return trimmed.to_string();
        }
    }
    let fresh = uuid::Uuid::new_v4().simple().to_string();
    let _ = fs::create_dir_all(app_data_dir);
    let _ = fs::write(&secret_path, &fresh);
    fresh
}
