use crate::config_gen;
use crate::mihomo_api;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::{lookup_host, TcpStream};
use tokio_rustls::TlsConnector;

const STEP_TIMEOUT: Duration = Duration::from_millis(3500);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomDomainRule {
    pub domain: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectProbeResult {
    pub status: String,
    pub resolved_ips: Vec<String>,
    pub tcp_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DohProbeResult {
    pub ok: bool,
    pub doh_ips: Vec<String>,
    pub dns_spoofed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteNodeProbe {
    pub name: String,
    pub kind: String,
    pub delay_ms: Option<u64>,
    pub reachable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnoseRouteResult {
    pub domain: String,
    pub direct: DirectProbeResult,
    pub doh: DohProbeResult,
    pub routes: Vec<RouteNodeProbe>,
    pub recommended_target: Option<String>,
}

pub fn load_custom_rules(app_data_dir: &Path) -> Vec<CustomDomainRule> {
    let path = app_data_dir.join("custom_rules.json");
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(list) = serde_json::from_str::<Vec<CustomDomainRule>>(&raw) {
            return list;
        }
    }
    Vec::new()
}

pub fn save_custom_rules(app_data_dir: &Path, rules: &[CustomDomainRule]) -> Result<(), String> {
    fs::create_dir_all(app_data_dir)
        .map_err(|e| format!("Не удалось создать каталог данных: {}", e))?;
    let path = app_data_dir.join("custom_rules.json");
    let json = serde_json::to_string_pretty(rules)
        .map_err(|e| format!("Ошибка сериализации правил: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Ошибка записи custom_rules.json: {}", e))
}

fn sanitize_domain(raw: &str) -> Result<String, String> {
    let cleaned = raw
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if cleaned.is_empty() || !cleaned.contains('.') || cleaned.contains(' ') {
        return Err("Введите корректное доменное имя (например, youtube.com)".to_string());
    }
    Ok(cleaned)
}

async fn probe_direct(domain: &str) -> DirectProbeResult {
    let resolve_res = tokio::time::timeout(STEP_TIMEOUT, lookup_host((domain, 443))).await;
    let addrs: Vec<std::net::SocketAddr> = match resolve_res {
        Ok(Ok(iter)) => iter.collect(),
        Ok(Err(e)) => {
            return DirectProbeResult {
                status: "Ошибка DNS".to_string(),
                resolved_ips: Vec::new(),
                tcp_ms: None,
                tls_ms: None,
                detail: format!("Системный резолв не удался: {}", e),
            };
        }
        Err(_) => {
            return DirectProbeResult {
                status: "Таймаут".to_string(),
                resolved_ips: Vec::new(),
                tcp_ms: None,
                tls_ms: None,
                detail: "Таймаут системного DNS-резолва (> 3.5 с)".to_string(),
            };
        }
    };

    let resolved_ips: Vec<String> = addrs.iter().map(|a| a.ip().to_string()).collect();
    let Some(target_addr) = addrs.first().copied() else {
        return DirectProbeResult {
            status: "Ошибка DNS".to_string(),
            resolved_ips,
            tcp_ms: None,
            tls_ms: None,
            detail: "DNS не вернул ни одного IP-адреса".to_string(),
        };
    };

    let tcp_start = Instant::now();
    let tcp_stream = match tokio::time::timeout(STEP_TIMEOUT, TcpStream::connect(target_addr)).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            let status = if e.kind() == ErrorKind::ConnectionReset {
                "Сброс TCP (ТСПУ)"
            } else {
                "Недоступен"
            };
            return DirectProbeResult {
                status: status.to_string(),
                resolved_ips,
                tcp_ms: None,
                tls_ms: None,
                detail: format!("TCP-соединение отклонено: {}", e),
            };
        }
        Err(_) => {
            return DirectProbeResult {
                status: "Таймаут".to_string(),
                resolved_ips,
                tcp_ms: None,
                tls_ms: None,
                detail: "Таймаут TCP-подключения на порт 443 (> 3.5 с)".to_string(),
            };
        }
    };
    let tcp_ms = tcp_start.elapsed().as_millis() as u64;

    let root_store = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let tls_config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| format!("{}", e))
    .map(|b| b.with_root_certificates(root_store).with_no_client_auth());

    let Ok(cfg) = tls_config else {
        return DirectProbeResult {
            status: "Ошибка TLS".to_string(),
            resolved_ips,
            tcp_ms: Some(tcp_ms),
            tls_ms: None,
            detail: "Не удалось инициализировать TLS-клиент".to_string(),
        };
    };

    let Ok(server_name) = ServerName::try_from(domain.to_string()) else {
        return DirectProbeResult {
            status: "Ошибка домена".to_string(),
            resolved_ips,
            tcp_ms: Some(tcp_ms),
            tls_ms: None,
            detail: "Некорректное имя SNI".to_string(),
        };
    };

    let connector = TlsConnector::from(Arc::new(cfg));
    let tls_start = Instant::now();
    match tokio::time::timeout(STEP_TIMEOUT, connector.connect(server_name, tcp_stream)).await {
        Ok(Ok(_)) => DirectProbeResult {
            status: "Доступен".to_string(),
            resolved_ips,
            tcp_ms: Some(tcp_ms),
            tls_ms: Some(tls_start.elapsed().as_millis() as u64),
            detail: "Прямое TLS-соединение успешно установлено".to_string(),
        },
        Ok(Err(e)) => {
            let msg = e.to_string();
            let is_rst = e.kind() == ErrorKind::ConnectionReset
                || e.kind() == ErrorKind::UnexpectedEof
                || msg.to_ascii_lowercase().contains("reset")
                || msg.to_ascii_lowercase().contains("eof");
            DirectProbeResult {
                status: if is_rst {
                    "Сброс TCP (ТСПУ)".to_string()
                } else {
                    "Ошибка TLS".to_string()
                },
                resolved_ips,
                tcp_ms: Some(tcp_ms),
                tls_ms: None,
                detail: format!("TLS-рукопожатие прервано: {}", msg),
            }
        }
        Err(_) => DirectProbeResult {
            status: "Таймаут".to_string(),
            resolved_ips,
            tcp_ms: Some(tcp_ms),
            tls_ms: None,
            detail: "Таймаут TLS-рукопожатия (> 3.5 с) — вероятна фильтрация SNI".to_string(),
        },
    }
}

async fn probe_doh(domain: &str, direct_ips: &[String]) -> DohProbeResult {
    let client = match reqwest::Client::builder()
        .no_proxy()
        .timeout(STEP_TIMEOUT)
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return DohProbeResult {
                ok: false,
                doh_ips: Vec::new(),
                dns_spoofed: false,
                detail: format!("Ошибка HTTP-клиента DoH: {}", e),
            };
        }
    };

    let url = format!("https://1.1.1.1/dns-query?name={}&type=A", domain);
    match client.get(&url).header("Accept", "application/dns-json").send().await {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(json) = resp.json::<Value>().await {
                let doh_ips: Vec<String> = json
                    .get("Answer")
                    .and_then(|a| a.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter(|item| item.get("type").and_then(|t| t.as_u64()) == Some(1))
                            .filter_map(|item| item.get("data").and_then(|d| d.as_str()))
                            .map(|s| s.to_string())
                            .collect()
                    })
                    .unwrap_or_default();

                let spoofed = !direct_ips.is_empty()
                    && !doh_ips.is_empty()
                    && direct_ips.iter().all(|ip| {
                        !doh_ips.contains(ip)
                            && (ip.starts_with("127.")
                                || ip.starts_with("10.")
                                || ip == "0.0.0.0"
                                || !direct_ips.iter().any(|d| d.split('.').take(2).eq(doh_ips[0].split('.').take(2))))
                    });

                let detail = if doh_ips.is_empty() {
                    "DoH 1.1.1.1 не вернул A-записей".to_string()
                } else if spoofed {
                    "Обнаружена вероятная DNS-подмена провайдера (системный DNS не совпадает с DoH)".to_string()
                } else {
                    "Системный DNS согласуется с DoH 1.1.1.1".to_string()
                };

                return DohProbeResult {
                    ok: true,
                    doh_ips,
                    dns_spoofed: spoofed,
                    detail,
                };
            }
            DohProbeResult {
                ok: false,
                doh_ips: Vec::new(),
                dns_spoofed: false,
                detail: "Некорректный JSON-ответ от 1.1.1.1".to_string(),
            }
        }
        Ok(resp) => DohProbeResult {
            ok: false,
            doh_ips: Vec::new(),
            dns_spoofed: false,
            detail: format!("DoH 1.1.1.1 вернул HTTP {}", resp.status()),
        },
        Err(e) => DohProbeResult {
            ok: false,
            doh_ips: Vec::new(),
            dns_spoofed: false,
            detail: format!("DoH 1.1.1.1 недоступен напрямую: {}", e),
        },
    }
}

pub async fn diagnose_domain(
    raw_domain: &str,
    core_connected: bool,
    controller_port: u16,
    mixed_port: u16,
    secret: &str,
) -> Result<DiagnoseRouteResult, String> {
    let domain = sanitize_domain(raw_domain)?;

    let direct = probe_direct(&domain).await;
    let doh = probe_doh(&domain, &direct.resolved_ips).await;

    let mut routes = Vec::new();
    let mut best_route: Option<(String, u64)> = None;

    if core_connected {
        let test_url = format!("https://{}", domain);
        if let Ok(proxies_json) = mihomo_api::get_proxies(controller_port, secret).await {
            if let Some(map) = proxies_json.get("proxies").and_then(|v| v.as_object()) {
                let mut candidates = Vec::new();
                for (name, item) in map {
                    let kind = item
                        .get("type")
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .to_string();
                    if matches!(
                        kind.as_str(),
                        "Direct" | "Reject" | "RejectDrop" | "Compatible" | "Pass" | "Selector" | "URLTest" | "Fallback" | "LoadBalance"
                    ) {
                        continue;
                    }
                    candidates.push((name.clone(), kind));
                }

                // Prioritize WARP nodes and test up to 16 active candidates
                candidates.sort_by_key(|(name, _)| {
                    if name.contains("MASQUE") {
                        0
                    } else if name.contains("AWG") || name.contains("WARP") {
                        1
                    } else {
                        2
                    }
                });
                candidates.truncate(16);

                for (name, kind) in candidates {
                    match mihomo_api::test_proxy_delay(
                        controller_port,
                        secret,
                        &name,
                        &test_url,
                        3500,
                    )
                    .await
                    {
                        Ok(ms) => {
                            if best_route.as_ref().map(|(_, best)| ms < *best).unwrap_or(true) {
                                best_route = Some((name.clone(), ms));
                            }
                            routes.push(RouteNodeProbe {
                                name,
                                kind,
                                delay_ms: Some(ms),
                                reachable: true,
                            });
                        }
                        Err(_) => {
                            routes.push(RouteNodeProbe {
                                name,
                                kind,
                                delay_ms: None,
                                reachable: false,
                            });
                        }
                    }
                }
            }
        }

        // Also run a direct HTTP probe through local mixed-port (current active route)
        if let Ok(proxy) = reqwest::Proxy::all(format!("http://127.0.0.1:{}", mixed_port)) {
            if let Ok(client) = reqwest::Client::builder()
                .proxy(proxy)
                .timeout(STEP_TIMEOUT)
                .build()
            {
                let t0 = Instant::now();
                let ok = client.head(&test_url).send().await.is_ok();
                routes.push(RouteNodeProbe {
                    name: "PROXY (Текущий контур)".to_string(),
                    kind: "Active".to_string(),
                    delay_ms: if ok { Some(t0.elapsed().as_millis() as u64) } else { None },
                    reachable: ok,
                });
            }
        }
    }

    routes.sort_by_key(|r| r.delay_ms.unwrap_or(u64::MAX));

    let recommended_target = if direct.status == "Доступен" && !doh.dns_spoofed {
        Some("DIRECT".to_string())
    } else {
        best_route.map(|(n, _)| n)
    };

    Ok(DiagnoseRouteResult {
        domain,
        direct,
        doh,
        routes,
        recommended_target,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartDnsDomainAnswer {
    pub domain: String,
    pub ips: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartDnsTestResult {
    pub cleaned_url: String,
    pub http_status: u16,
    pub latency_ms: u64,
    pub answers: Vec<SmartDnsDomainAnswer>,
}

fn build_dns_a_query(domain: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    // 12-byte header: ID=0x1234, Flags=0x0100 (RD=1), QDCOUNT=1
    pkt.extend_from_slice(&[0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for label in domain.split('.').filter(|l| !l.is_empty()) {
        let bytes = label.as_bytes();
        pkt.push(bytes.len().min(63) as u8);
        pkt.extend_from_slice(&bytes[..bytes.len().min(63)]);
    }
    pkt.push(0);
    pkt.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]); // QTYPE=A, QCLASS=IN
    pkt
}

fn skip_dns_name(pkt: &[u8], mut pos: usize) -> Option<usize> {
    for _ in 0..128 {
        if pos >= pkt.len() {
            return None;
        }
        let len = pkt[pos];
        if len == 0 {
            return Some(pos + 1);
        }
        if (len & 0xC0) == 0xC0 {
            return if pos + 1 < pkt.len() {
                Some(pos + 2)
            } else {
                None
            };
        }
        pos = pos.checked_add(1 + (len as usize))?;
    }
    None
}

fn parse_dns_a_answers(pkt: &[u8]) -> Vec<String> {
    let mut ips = Vec::new();
    if pkt.len() < 12 {
        return ips;
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]);
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]);

    let mut pos = 12usize;
    for _ in 0..qdcount {
        let Some(next) = skip_dns_name(pkt, pos) else {
            return ips;
        };
        if next + 4 > pkt.len() {
            return ips;
        }
        pos = next + 4;
    }

    for _ in 0..ancount {
        let Some(next) = skip_dns_name(pkt, pos) else {
            break;
        };
        if next + 10 > pkt.len() {
            break;
        }
        let rtype = u16::from_be_bytes([pkt[next], pkt[next + 1]]);
        let rdlength = u16::from_be_bytes([pkt[next + 8], pkt[next + 9]]) as usize;
        let rdata_start = next + 10;
        if rdata_start + rdlength > pkt.len() {
            break;
        }
        if rtype == 1 && rdlength == 4 {
            ips.push(format!(
                "{}.{}.{}.{}",
                pkt[rdata_start],
                pkt[rdata_start + 1],
                pkt[rdata_start + 2],
                pkt[rdata_start + 3]
            ));
        }
        pos = rdata_start + rdlength;
    }
    ips
}

pub async fn test_smart_dns_endpoint(raw_dns_url: String) -> Result<SmartDnsTestResult, String> {
    let normalized = config_gen::normalize_dns_entry(&raw_dns_url)?;
    let cleaned_url = normalized
        .split('#')
        .next()
        .unwrap_or(&normalized)
        .trim()
        .to_string();

    let domains = ["chatgpt.com", "gemini.google.com"];
    let t_total = Instant::now();
    let mut last_status = 0u16;
    let mut answers = Vec::new();

    if cleaned_url.starts_with("https://") {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| format!("Ошибка HTTP-клиента: {}", e))?;

        for dom in domains {
            let query_wire = build_dns_a_query(dom);
            let mut resp_res = client
                .post(&cleaned_url)
                .header("Content-Type", "application/dns-message")
                .header("Accept", "application/dns-message")
                .body(query_wire.clone())
                .send()
                .await;

            // Fallback to RFC 8484 GET ?dns=... if POST returned 400/405/415
            if let Ok(ref resp) = resp_res {
                if matches!(resp.status().as_u16(), 400 | 405 | 415) {
                    let b64 = URL_SAFE_NO_PAD.encode(&query_wire);
                    let sep = if cleaned_url.contains('?') { '&' } else { '?' };
                    let get_url = format!("{}{}dns={}", cleaned_url, sep, b64);
                    resp_res = client
                        .get(&get_url)
                        .header("Accept", "application/dns-message")
                        .send()
                        .await;
                }
            }

            match resp_res {
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    last_status = code;
                    if resp.status().is_success() {
                        match resp.bytes().await {
                            Ok(bytes) => {
                                let ips = parse_dns_a_answers(&bytes);
                                answers.push(SmartDnsDomainAnswer {
                                    domain: dom.to_string(),
                                    ips,
                                    error: None,
                                });
                            }
                            Err(e) => answers.push(SmartDnsDomainAnswer {
                                domain: dom.to_string(),
                                ips: Vec::new(),
                                error: Some(format!("Ошибка чтения ответа: {}", e)),
                            }),
                        }
                    } else {
                        answers.push(SmartDnsDomainAnswer {
                            domain: dom.to_string(),
                            ips: Vec::new(),
                            error: Some(format!("HTTP {}", code)),
                        });
                    }
                }
                Err(e) => answers.push(SmartDnsDomainAnswer {
                    domain: dom.to_string(),
                    ips: Vec::new(),
                    error: Some(format!("Ошибка запроса: {}", e)),
                }),
            }
        }
    } else if let Ok(ipv4) = cleaned_url.parse::<std::net::Ipv4Addr>() {
        let target = std::net::SocketAddr::new(std::net::IpAddr::V4(ipv4), 53);
        for dom in domains {
            let query_wire = build_dns_a_query(dom);
            let res = async {
                let sock = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
                sock.connect(target).await?;
                sock.send(&query_wire).await?;
                let mut buf = [0u8; 1024];
                let n = tokio::time::timeout(Duration::from_millis(3500), sock.recv(&mut buf))
                    .await
                    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "Таймаут UDP:53"))??;
                Ok::<Vec<String>, std::io::Error>(parse_dns_a_answers(&buf[..n]))
            }
            .await;

            match res {
                Ok(ips) => {
                    last_status = 200;
                    answers.push(SmartDnsDomainAnswer {
                        domain: dom.to_string(),
                        ips,
                        error: None,
                    });
                }
                Err(e) => answers.push(SmartDnsDomainAnswer {
                    domain: dom.to_string(),
                    ips: Vec::new(),
                    error: Some(format!("UDP :53 — {}", e)),
                }),
            }
        }
    } else {
        return Err(
            "Прямой тест поддерживает DoH (https://...) и IPv4; для DoT/DoQ проверьте работу через ядро mihomo."
                .to_string(),
        );
    }

    Ok(SmartDnsTestResult {
        cleaned_url,
        http_status: last_status,
        latency_ms: t_total.elapsed().as_millis() as u64,
        answers,
    })
}
