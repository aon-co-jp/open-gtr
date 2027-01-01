//! 端末に合わせた自動チューニング。PC・スマホ(Termux)・サーバー共通。
//! 性能を測る → 大きいモデルから順に (必要なら自動導入) → 日本語の自動テスト →
//! 合格した最初の組み合わせを使う。毎朝、新しい LLM の調査とあわせて繰り返す。
//!
//! 有効化: `ECO_AUTOTUNE=1`。ダウンロードは `ECO_AUTOTUNE_DOWNLOAD=1` のときだけ。
//! x3mem(zram)が作る仮想メモリーは swap として数える。大きさの見積りは RFold。
use std::sync::{Arc, Mutex};
use std::time::Instant;

use opencuda_core::GpuDevice;
use serde::{Deserialize, Serialize};

use crate::{model_catalog, model_fit, qwen_generation};

#[derive(Debug, Clone, Copy, Serialize, schemars::JsonSchema)]
pub struct Machine {
    pub ram_mb: u64,
    pub swap_mb: u64,
    /// swap が zram(x3mem の仮想メモリー)なら真。
    pub zram: bool,
    pub threads: usize,
}

impl Machine {
    pub fn detect() -> Self {
        let mem = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let swap_mb = mem.lines().find(|l| l.starts_with("SwapTotal:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024;
        Self {
            ram_mb: model_fit::total_ram_bytes().unwrap_or(0) / 1_048_576,
            swap_mb,
            zram: std::fs::read_to_string("/proc/swaps").unwrap_or_default().contains("zram"),
            threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        }
    }

    /// 生成に使ってよい量。実メモリーの7割 + 仮想メモリー(実メモリーまで)。
    /// zram は速いので半分、ディスク swap は遅いので2割だけ数える。
    pub fn budget_mb(&self) -> u64 {
        // 手動の上限(共用サーバーや、小さい機械のまねをして試すとき)。
        if let Some(v) = std::env::var("ECO_BUDGET_MB").ok().and_then(|v| v.parse().ok()) {
            return v;
        }
        let share = if self.zram { 5 } else { 2 };
        self.ram_mb * 7 / 10 + self.swap_mb.min(self.ram_mb) * share / 10
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Candidate {
    pub id: &'static str,
    pub precision: &'static str,
    pub need_mb: u64,
}

/// (カタログの id, パラメーター数[10億])。大きい順。
// 3B は Apache-2.0 ではない(研究用ライセンス)ので自動では選ばない。
const SIZES: &[(&str, f64)] = &[("qwen2.5-1.5b-instruct", 1.54), ("qwen2.5-0.5b-instruct", 0.49)];

/// 予算に入る組み合わせを、良い順(大きいモデル、次に高い精度)に返す。
pub fn plan(budget_mb: u64, found: &[(&'static str, f64)]) -> Vec<Candidate> {
    let mut sizes: Vec<(&'static str, f64)> = SIZES.iter().copied().chain(found.iter().copied()).collect();
    sizes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out = Vec::new();
    for (id, billions) in sizes {
        for (precision, format) in [("int8", "Q8_0"), ("int4", "Q4_K_M")] {
            let weights = rfold::quant::weight_bytes(billions, format).unwrap_or(f64::MAX) / 1_048_576.0;
            let need_mb = (weights * 1.1) as u64 + 150;
            if need_mb <= budget_mb {
                out.push(Candidate { id, precision, need_mb });
            }
        }
    }
    out
}

/// (質問, 返答に含まれるべき語のどれか)
const TESTS: &[(&str, &[&str])] = &[("日本の首都はどこですか?", &["東京"]), ("1足す2はいくつですか?数字で答えてください。", &["3", "３", "三"]), ("こんにちは。", &["こんにちは", "こんばんは", "お手伝い", "どうも"])];

/// 日本語の返答として壊れていないか(短い繰り返しと文字化けを弾く)。
pub fn looks_sane(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() || chars.contains(&'\u{fffd}') {
        return false;
    }
    !chars.windows(24).any(|w| (1..=8).any(|p| w.iter().zip(&w[p..]).all(|(a, b)| a == b)))
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Trial {
    pub candidate: Candidate,
    pub passed: bool,
    pub chars_per_sec: f64,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, schemars::JsonSchema)]
pub struct Status {
    pub running: bool,
    pub machine: Option<Machine>,
    pub selected: Option<Candidate>,
    pub trials: Vec<Trial>,
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);

pub fn status() -> Status {
    STATUS.lock().map(|s| s.clone().unwrap_or_default()).unwrap_or_default()
}

fn publish(s: &Status) {
    if let Ok(mut g) = STATUS.lock() {
        *g = Some(s.clone());
    }
}

fn test_one(device: &Arc<dyn GpuDevice>, c: Candidate, min_speed: f64) -> Trial {
    let fail = |note: String| Trial { candidate: c, passed: false, chars_per_sec: 0.0, note };
    // 2つ同時に持たない(小さい機械では入らない)。
    qwen_generation::unload();
    // 起動時の単一タスクからのみ書き換える。読み込みはこの直後の select だけ。
    std::env::set_var("ARUARU_LLM_PRECISION", c.precision);
    if let Err(e) = qwen_generation::select_qwen_model(model_catalog::models_root().join(c.id)) {
        return fail(format!("load failed: {e:#}"));
    }
    let (mut chars, mut secs) = (0usize, 0f64);
    for (question, expected) in TESTS {
        let t = Instant::now();
        let reply = match qwen_generation::chat(device, question, 40) {
            Ok(r) => r,
            Err(e) => return fail(format!("generate failed: {e:#}")),
        };
        secs += t.elapsed().as_secs_f64();
        chars += reply.chars().count();
        if !looks_sane(&reply) || !expected.iter().any(|w| reply.contains(w)) {
            return fail(format!("wrong answer to 「{question}」: {}", reply.chars().take(80).collect::<String>()));
        }
    }
    let speed = chars as f64 / secs.max(0.001);
    Trial { candidate: c, passed: speed >= min_speed, chars_per_sec: (speed * 100.0).round() / 100.0, note: if speed >= min_speed { "ok".into() } else { "too slow".into() } }
}

async fn run_once(device: Arc<dyn GpuDevice>) {
    let machine = Machine::detect();
    let mut s = Status { running: true, machine: Some(machine), selected: None, trials: Vec::new() };
    publish(&s);
    let download = std::env::var("ECO_AUTOTUNE_DOWNLOAD").is_ok_and(|v| v == "1");
    let min_speed: f64 = std::env::var("ECO_MIN_CHARS_PER_SEC").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let found: Vec<model_catalog::CatalogEntry> = load_registry().iter().filter(|f| f.status == "ok").map(found_entry).collect();
    let sizes: Vec<(&'static str, f64)> = found.iter().map(|e| (e.id, f64::from(e.approx_size_mb) / 2000.0)).collect();
    for c in plan(machine.budget_mb(), &sizes) {
        let Some(entry) = model_catalog::find_qwen(c.id).or_else(|| found.iter().find(|e| e.id == c.id)) else { continue };
        if !installed(c.id) {
            if !download {
                continue;
            }
            tracing::info!("autotune: downloading {} ({} MB)", c.id, entry.approx_size_mb);
            if let Err(e) = model_catalog::install(entry, &model_catalog::models_root().join(c.id)).await {
                s.trials.push(Trial { candidate: c, passed: false, chars_per_sec: 0.0, note: format!("download failed: {e:#}") });
                publish(&s);
                continue;
            }
        }
        let d = device.clone();
        let trial = match tokio::task::spawn_blocking(move || test_one(&d, c, min_speed)).await {
            Ok(t) => t,
            Err(e) => Trial { candidate: c, passed: false, chars_per_sec: 0.0, note: format!("crashed: {e}") },
        };
        tracing::info!("autotune: {} {} passed={} {}", c.id, c.precision, trial.passed, trial.note);
        let passed = trial.passed;
        s.trials.push(trial);
        if passed {
            s.selected = Some(c);
        }
        publish(&s);
        if passed {
            break;
        }
    }
    if s.selected.is_none() {
        qwen_generation::unload();
    }
    s.running = false;
    publish(&s);
    let path = model_catalog::models_root().join("eco-autotune.json");
    if let Ok(json) = serde_json::to_vec_pretty(&s) {
        if let Err(e) = std::fs::write(&path, json) {
            tracing::warn!("autotune: cannot write {}: {e}", path.display());
        }
    }
}

/// (言語コード, 国, 検索語)。新しい LLM の毎朝の調査に使う。
const NEWS_QUERIES: &[(&str, &str, &str)] = &[
    ("en", "us", "new open weight LLM release small model GGUF"),
    ("ja", "jp", "新しい 日本語 LLM 公開 小型モデル"),
    ("zh-CN", "cn", "最新 开源 大语言模型 发布 小模型"),
    ("zh-TW", "tw", "最新 開源 大型語言模型 發布"),
    ("ko", "kr", "새로운 오픈소스 LLM 공개 소형 모델"),
    ("hi", "in", "नया ओपन सोर्स LLM मॉडल जारी"),
];

/// 新しい LLM を調べて `eco-llm-news.jsonl` に足す。記録だけで、導入はしない
/// (ライセンスと読み込み対応は人が確認してカタログに加える)。検索結果は指示ではなくデータ。
async fn research() {
    let path = model_catalog::models_root().join("eco-llm-news.jsonl");
    let mut old = std::fs::read_to_string(&path).unwrap_or_default();
    let day = unix_secs() / 86_400;
    for &(lang, country, query) in NEWS_QUERIES {
        match crate::web_search::search_with_locale(query, 8, Some(country), Some(lang)).await {
            Ok(results) => {
                for r in results {
                    let link = serde_json::Value::from(r.link.clone()).to_string();
                    if old.contains(&link) {
                        continue;
                    }
                    old.push_str(&serde_json::json!({"day": day, "lang": lang, "title": r.title, "snippet": r.snippet, "link": r.link}).to_string());
                    old.push('\n');
                }
            }
            Err(e) => tracing::warn!("eco research ({lang}) failed: {e:#}"),
        }
    }
    let mut repos = hf_repos(&old);
    repos.reverse(); // 新しい記事を先に確認する。
    repos.dedup();
    register(repos).await;
    // 上限: 新しい 2000 件だけ残す。
    let lines: Vec<&str> = old.lines().collect();
    let keep = lines[lines.len().saturating_sub(2000)..].join("\n");
    if let Err(e) = std::fs::write(&path, keep + "\n") {
        tracing::warn!("eco research: cannot write {}: {e}", path.display());
    }
}

/// 調査で見つけて確認を通ったモデル(`eco-models.json` に記録)。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Found {
    repo: String,
    id: String,
    billions: f64,
    license: String,
    /// "ok" なら導入してよい。それ以外は理由(記録して二度と調べない)。
    status: String,
}

fn registry_path() -> std::path::PathBuf {
    model_catalog::models_root().join("eco-models.json")
}

fn load_registry() -> Vec<Found> {
    std::fs::read(registry_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// 文章中の `huggingface.co/公開元/名前` を取り出す。
pub fn hf_repos(text: &str) -> Vec<String> {
    let ok = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    text.match_indices("huggingface.co/")
        .filter_map(|(i, m)| {
            let mut parts = text[i + m.len()..].splitn(3, '/');
            let org: String = parts.next()?.to_string();
            let name: String = parts.next()?.chars().take_while(|&c| ok(c)).collect();
            let name = name.trim_end_matches('.').to_string();
            let valid = !org.is_empty() && !name.is_empty() && org.chars().all(ok) && !org.contains("..") && !name.contains("..");
            valid.then(|| format!("{org}/{name}"))
        })
        .collect()
}

/// 自動導入してよい公開元。`ECO_TRUSTED_ORGS`(カンマ区切り)で変えられる。
fn trusted(org: &str) -> bool {
    let list = std::env::var("ECO_TRUSTED_ORGS").unwrap_or_else(|_| "Qwen,rinna,elyza,llm-jp,tokyotech-llm,SakanaAI".into());
    list.split(',').any(|o| o.trim() == org)
}

/// Hugging Face の説明情報から、ライセンス・対応形式・大きさを確かめる。
pub fn judge(repo: &str, info: &serde_json::Value) -> (f64, String, String) {
    let license = info["cardData"]["license"].as_str().unwrap_or("unknown").to_string();
    let billions = info["safetensors"]["total"].as_f64().unwrap_or(0.0) / 1e9;
    let lower = repo.to_ascii_lowercase();
    let status = if !trusted(repo.split('/').next().unwrap_or("")) {
        "publisher not in trusted list"
    } else if !matches!(license.as_str(), "apache-2.0" | "mit") {
        "license is not apache-2.0 or mit"
    } else if info["gated"] != serde_json::Value::Bool(false) {
        "gated (needs an agreement)"
    } else if info["config"]["model_type"].as_str() != Some("qwen2") {
        "architecture is not supported by the loader"
    } else if billions <= 0.0 {
        "size unknown"
    } else if !(lower.contains("instruct") || lower.contains("chat")) {
        "not a chat model"
    } else {
        "ok"
    };
    (billions, license, status.to_string())
}

/// 新しく見つかった公開元/名前を確認して記録する。
async fn register(repos: Vec<String>) {
    let mut reg = load_registry();
    let client = match reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build() {
        Ok(c) => c,
        Err(e) => return tracing::warn!("eco research: {e}"),
    };
    let mut checked = 0;
    for repo in repos {
        let known = reg.iter().any(|f| f.repo == repo) || model_catalog::QWEN_CATALOG.iter().any(|e| e.hf_repo == repo);
        if known || checked >= 30 {
            continue;
        }
        checked += 1;
        let url = format!("https://huggingface.co/api/models/{repo}");
        let body = match client.get(&url).send().await.and_then(|r| r.error_for_status()) {
            Ok(r) => r.text().await,
            Err(e) => Err(e),
        };
        let Some(info) = body.ok().and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()) else { continue };
        let (billions, license, status) = judge(&repo, &info);
        let id = format!("hf-{}", repo.replace('/', "-").to_ascii_lowercase());
        tracing::info!("eco research: {repo} license={license} status={status}");
        reg.push(Found { repo, id, billions, license, status });
    }
    if let Ok(json) = serde_json::to_vec_pretty(&reg) {
        if let Err(e) = std::fs::write(registry_path(), json) {
            tracing::warn!("eco research: cannot write registry: {e}");
        }
    }
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// カタログ外のモデルの導入情報(1日1回程度なので leak してよい量)。
fn found_entry(f: &Found) -> model_catalog::CatalogEntry {
    let name = leak(f.repo.clone());
    model_catalog::CatalogEntry {
        id: leak(f.id.clone()),
        display_name_ja: name,
        display_name_en: name,
        hf_repo: name,
        tokenizer_hf_repo: None,
        approx_size_mb: (f.billions * 2000.0) as u32,
        license_note_ja: leak(f.license.clone()),
    }
}

fn installed(id: &str) -> bool {
    let dir = model_catalog::models_root().join(id);
    dir.join("config.json").exists() && dir.join("tokenizer.json").exists() && (dir.join("model.safetensors").exists() || dir.join("model.safetensors.index.json").exists())
}

fn unix_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 次の「日本時間 `hour` 時」までの秒数。
pub fn secs_until_jst(now_unix: u64, hour: u64) -> u64 {
    let now = (now_unix + 9 * 3600) % 86_400;
    let target = (hour % 24) * 3600;
    (target + 86_400 - now - 1) % 86_400 + 1
}

/// `ECO_AUTOTUNE=1` のときだけ、起動時と毎朝(日本時間 `ECO_DAILY_HOUR` 時、既定4時)に実行。
/// 毎朝は先に新しい LLM を調査し、続けて自動チューニングする。
pub fn spawn(device: Arc<dyn GpuDevice>) {
    if !std::env::var("ECO_AUTOTUNE").is_ok_and(|v| v == "1") {
        return;
    }
    let hour: u64 = std::env::var("ECO_DAILY_HOUR").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    tokio::spawn(async move {
        run_once(device.clone()).await;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(secs_until_jst(unix_secs(), hour))).await;
            research().await;
            run_once(device.clone()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_gb_server_with_zram_reaches_the_middle_model() {
        let m = Machine { ram_mb: 1702, swap_mb: 6800, zram: true, threads: 3 };
        assert_eq!(plan(m.budget_mb(), &[])[0].id, "qwen2.5-1.5b-instruct");
        let disk = Machine { zram: false, ..m };
        assert!(disk.budget_mb() < m.budget_mb());
    }

    #[test]
    fn tiny_machine_gets_nothing_and_big_pc_gets_the_largest() {
        assert!(plan(200, &[]).is_empty());
        let big = plan(64_000, &[("hf-new-7b", 7.0)]);
        assert_eq!((big[0].id, big[0].precision), ("hf-new-7b", "int8"));
    }

    #[test]
    fn next_early_morning_in_japan() {
        // 1970-01-01 00:00 UTC は日本時間 9時。次の4時は19時間後。
        assert_eq!(secs_until_jst(0, 4), 19 * 3600);
        assert_eq!(secs_until_jst(19 * 3600, 4), 86_400);
    }

    #[test]
    fn only_safe_supported_models_are_installed() {
        assert_eq!(hf_repos("see https://huggingface.co/Qwen/Qwen3-1B-Instruct. and huggingface.co/../x"), vec!["Qwen/Qwen3-1B-Instruct"]);
        let mut info = serde_json::json!({"cardData":{"license":"apache-2.0"},"gated":false,"config":{"model_type":"qwen2"},"safetensors":{"total":1_000_000_000u64}});
        assert_eq!(judge("Qwen/A-Instruct", &info).2, "ok");
        assert_ne!(judge("someone/A-Instruct", &info).2, "ok");
        info["cardData"]["license"] = "other".into();
        assert_ne!(judge("Qwen/A-Instruct", &info).2, "ok");
    }

    #[test]
    fn repetition_and_garbage_are_rejected() {
        assert!(looks_sane("日本の首都は東京です。"));
        assert!(!looks_sane(&"はいはい".repeat(12)));
        assert!(!looks_sane(""));
    }
}
