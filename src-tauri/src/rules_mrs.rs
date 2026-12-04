use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MRS_BASE_URL: &str =
    "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite";
const ONE_WEEK_SECS: u64 = 7 * 24 * 3600;

pub const MRS_RULE_SETS: &[(&str, &str)] = &[
    ("openai", "openai.mrs"),
    ("youtube", "youtube.mrs"),
    ("discord", "discord.mrs"),
    ("telegram", "telegram.mrs"),
    ("meta", "meta.mrs"),
    ("twitch", "twitch.mrs"),
    ("category-games", "category-games.mrs"),
    ("geolocation-!cn", "geolocation-!cn.mrs"),
    ("category-ru", "category-ru.mrs"),
    ("category-bittorrent", "category-bittorrent.mrs"),
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MrsCacheMeta {
    pub last_checked_at: u64,
    pub files: HashMap<String, u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MrsCacheStatus {
    pub total_count: usize,
    pub ready_count: usize,
    pub last_checked_at: u64,
    pub cached_names: Vec<String>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn rules_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("rules")
}

pub fn has_valid_mrs(app_data_dir: &Path, name: &str) -> bool {
    let file_path = rules_dir(app_data_dir).join(format!("{}.mrs", name));
    fs::metadata(file_path)
        .map(|m| m.is_file() && m.len() > 16)
        .unwrap_or(false)
}

pub fn get_mrs_status(app_data_dir: &Path) -> MrsCacheStatus {
    let meta_path = app_data_dir.join("mrs_meta.json");
    let meta: MrsCacheMeta = fs::read_to_string(meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let mut cached_names = Vec::new();
    for (name, _) in MRS_RULE_SETS {
        if has_valid_mrs(app_data_dir, name) {
            cached_names.push((*name).to_string());
        }
    }

    MrsCacheStatus {
        total_count: MRS_RULE_SETS.len(),
        ready_count: cached_names.len(),
        last_checked_at: meta.last_checked_at,
        cached_names,
    }
}

/// Downloads `.mrs` rule files atomically into `<app_data_dir>/rules/` (`filesDir/rules/`) with a 3-minute timeout
/// and weekly throttling (unless `force` is true). Never fails app startup if GitHub is unreachable.
pub async fn sync_mrs_rules(app_data_dir: &Path, force: bool) -> Result<MrsCacheStatus, String> {
    let dir = rules_dir(app_data_dir);
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Не удалось создать каталог rules: {}", e))?;

    let meta_path = app_data_dir.join("mrs_meta.json");
    let mut meta: MrsCacheMeta = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let now = now_secs();
    if !force && now.saturating_sub(meta.last_checked_at) < ONE_WEEK_SECS {
        return Ok(get_mrs_status(app_data_dir));
    }

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| format!("Ошибка создания HTTP-клиента .mrs: {}", e))?;

    for (name, file_name) in MRS_RULE_SETS {
        let url = format!("{}/{}", MRS_BASE_URL, file_name);
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() > 16 {
                        let tmp_path = dir.join(format!("{}.tmp", file_name));
                        let target_path = dir.join(file_name);
                        if fs::write(&tmp_path, &bytes).is_ok() {
                            if fs::rename(&tmp_path, &target_path).is_ok() {
                                meta.files.insert((*name).to_string(), bytes.len() as u64);
                            } else {
                                let _ = fs::remove_file(&tmp_path);
                            }
                        }
                    }
                }
            }
        }
    }

    meta.last_checked_at = now;
    if let Ok(json) = serde_json::to_string_pretty(&meta) {
        let _ = fs::write(&meta_path, json);
    }

    Ok(get_mrs_status(app_data_dir))
}
