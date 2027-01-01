//! mistral.rs を端末(VPS・Windows PC・Android)に合わせて選び、導入し、試してから使う。
//! 取得は公式 GitHub リリース(SHA-256 を照合)と Hugging Face の Qwen 公式だけ。
//! 常駐サービスの登録や公開はしない。待ち受けは 127.0.0.1 のみ。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const VERSION: &str = "v0.9.5";
const RELEASE: &str = "https://api.github.com/repos/EricLBuehler/mistral.rs/releases/tags/v0.9.5";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Vps,
    Pc,
    Phone,
}

#[derive(Debug, Clone, Copy)]
pub struct Machine {
    pub target: Target,
    pub ram_mb: u64,
    pub swap_mb: u64,
    pub threads: usize,
}

/// 大きい順。常駐量と読み込み中の最大量は PC の実測(mistral.rs 0.9.5 CPU、q8_0)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Model {
    pub dir: &'static str,
    pub repo: &'static str,
    pub resident_mb: u64,
    pub peak_mb: u64,
    pub noncommercial: bool,
}

const MODELS: &[Model] = &[
    Model { dir: "qwen2.5-3b-instruct", repo: "Qwen/Qwen2.5-3B-Instruct", resident_mb: 3600, peak_mb: 10100, noncommercial: true },
    Model { dir: "qwen2.5-1.5b-instruct", repo: "Qwen/Qwen2.5-1.5B-Instruct", resident_mb: 1950, peak_mb: 5100, noncommercial: false },
    Model { dir: "qwen2.5-0.5b-instruct", repo: "Qwen/Qwen2.5-0.5B-Instruct", resident_mb: 850, peak_mb: 2500, noncommercial: false },
];

/// 端末に入る候補を良い順に返す。スマホは他の用途のために実メモリーの半分まで、
/// PC は7割まで。読み込み中の一時的な量は仮想メモリーも数える。
/// VPS は 1.5B に固定する(利用者の指定)。実メモリーを超える分は仮想メモリーを使う。
pub fn candidates(m: Machine, noncommercial_ok: bool) -> Vec<Model> {
    let share = if m.target == Target::Pc { 70 } else { 50 };
    let resident = m.ram_mb * share / 100;
    let peak = m.ram_mb + m.swap_mb;
    if m.target == Target::Vps {
        return MODELS.iter().copied().filter(|c| c.dir == "qwen2.5-1.5b-instruct" && c.peak_mb <= peak).collect();
    }
    MODELS.iter().copied().filter(|c| (noncommercial_ok || !c.noncommercial) && c.resident_mb <= resident && c.peak_mb <= peak).collect()
}

/// 配布ファイル名。Android 用は配られていないので、Termux の proot-distro(Ubuntu)内の
/// Linux として動かす(未確認)。
pub fn asset(os: &str, arch: &str, old_arm: bool) -> Result<&'static str, String> {
    match (os, arch) {
        ("windows", "x86_64") => Ok("mistralrs-cpu-x86_64-pc-windows-msvc.zip"),
        ("linux", "x86_64") => Ok("mistralrs-cpu-x86_64-unknown-linux-gnu.tar.gz"),
        ("linux", "aarch64") if old_arm => Ok("mistralrs-cpu-aarch64-unknown-linux-gnu-v8_0.tar.gz"),
        ("linux", "aarch64") => Ok("mistralrs-cpu-aarch64-unknown-linux-gnu.tar.gz"),
        ("android", _) => Err("mistral.rs has no Android build: in Termux run `proot-distro install ubuntu`, then run gtr inside it (not yet verified on a phone)".into()),
        _ => Err(format!("no mistral.rs build for {os} {arch}")),
    }
}

fn meminfo_mb(text: &str, key: &str) -> u64 {
    text.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024
}

fn detect(forced: Option<Target>) -> Result<Machine, String> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let (ram_mb, swap_mb) = if cfg!(windows) {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", "$c=Get-CimInstance Win32_OperatingSystem; \"$($c.TotalVisibleMemorySize) $($c.SizeStoredInPagingFiles)\""])
            .output()
            .map_err(|e| format!("powershell: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut n = text.split_whitespace().map(|v| v.parse::<u64>().unwrap_or(0) / 1024);
        (n.next().unwrap_or(0), n.next().unwrap_or(0))
    } else {
        let mem = fs::read_to_string("/proc/meminfo").map_err(|e| format!("/proc/meminfo: {e}"))?;
        (meminfo_mb(&mem, "MemTotal:"), meminfo_mb(&mem, "SwapTotal:"))
    };
    if ram_mb == 0 {
        return Err("could not read the memory size".into());
    }
    let android = Path::new("/system/build.prop").exists() || std::env::var_os("TERMUX_VERSION").is_some();
    // 小さい Linux は共用サーバーとみなす。違うときは --target で指定する。
    let auto = if android {
        Target::Phone
    } else if !cfg!(windows) && ram_mb < 4096 {
        Target::Vps
    } else {
        Target::Pc
    };
    Ok(Machine { target: forced.unwrap_or(auto), ram_mb, swap_mb, threads })
}

fn home() -> Result<PathBuf, String> {
    if let Some(v) = std::env::var_os("GTR_MISTRAL_HOME") {
        return Ok(v.into());
    }
    let base = std::env::var_os(if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" }).ok_or("no home folder")?;
    Ok(PathBuf::from(base).join(if cfg!(windows) { "gtr-mistral" } else { ".cache/gtr-mistral" }))
}

fn models_root() -> Result<PathBuf, String> {
    match std::env::var_os("GTR_MISTRAL_MODELS") {
        Some(v) => Ok(v.into()),
        None => Ok(home()?.join("models")),
    }
}

/// 一時ファイルへ取得し、長さと(指定があれば)SHA-256 が合うときだけ置き換える。
fn download(url: &str, dest: &Path, sha256: Option<&str>) -> Result<(), String> {
    if dest.exists() && sha256.is_none() {
        return Ok(());
    }
    let res = ureq::get(url).set("user-agent", "gtr").call().map_err(|e| format!("{url}: {e}"))?;
    let length: Option<u64> = res.header("content-length").and_then(|v| v.parse().ok());
    let part = dest.with_extension("part");
    let mut out = fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    let (mut reader, mut hash, mut total) = (res.into_reader(), Sha256::new(), 0u64);
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("{url}: {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", part.display()))?;
        total += n as u64;
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if length.is_some_and(|l| l != total) || sha256.is_some_and(|w| w != got) {
        let _ = fs::remove_file(&part);
        return Err(format!("{url}: the download is incomplete or its checksum differs"));
    }
    fs::rename(&part, dest).map_err(|e| format!("{}: {e}", dest.display()))
}

fn install_binary() -> Result<PathBuf, String> {
    if let Some(v) = std::env::var_os("GTR_MISTRAL_BIN") {
        return Ok(v.into());
    }
    let old_arm = cfg!(target_arch = "aarch64") && !fs::read_to_string("/proc/cpuinfo").unwrap_or_default().contains("asimddp");
    let name = asset(std::env::consts::OS, std::env::consts::ARCH, old_arm)?;
    let dir = home()?.join(VERSION);
    let exe = dir.join(if cfg!(windows) { "mistralrs.exe" } else { "mistralrs" });
    if exe.exists() {
        return Ok(exe);
    }
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let release: Value = ureq::get(RELEASE).set("user-agent", "gtr").call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())?;
    let found = release["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == name)).ok_or_else(|| format!("{name} is not in the release"))?;
    let sha = found["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or("the release has no checksum; nothing was installed")?;
    let url = found["browser_download_url"].as_str().ok_or("no download address")?;
    let archive = dir.join(name);
    download(url, &archive, Some(sha))?;
    let ok = Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&dir).status().map_err(|e| format!("tar: {e}"))?.success();
    if !ok || !exe.exists() {
        return Err(format!("could not unpack {name} into {}", dir.display()));
    }
    Ok(exe)
}

fn install_model(m: Model) -> Result<PathBuf, String> {
    let dir = models_root()?.join(m.dir);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let get = |f: &str| download(&format!("https://huggingface.co/{}/resolve/main/{f}", m.repo), &dir.join(f), None);
    for f in ["config.json", "generation_config.json", "tokenizer.json", "tokenizer_config.json"] {
        get(f)?;
    }
    let index = "model.safetensors.index.json";
    if !dir.join("model.safetensors").exists() {
        if m.noncommercial || dir.join(index).exists() {
            get(index)?;
            let v: Value = serde_json::from_slice(&fs::read(dir.join(index)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let mut parts: Vec<&str> = v["weight_map"].as_object().ok_or("bad weight index")?.values().filter_map(Value::as_str).collect();
            parts.sort_unstable();
            parts.dedup();
            for f in parts {
                if f.contains(['/', '\\']) || !f.ends_with(".safetensors") {
                    return Err(format!("unexpected weight file name: {f}"));
                }
                get(f)?;
            }
        } else {
            get("model.safetensors")?;
        }
    }
    Ok(dir)
}

fn serve_command(exe: &Path, model: &Path, port: u16) -> Command {
    let mut c = Command::new(exe);
    c.arg("serve").arg("-m").arg(model).args(["--isq", "q8_0", "--cpu", "--host", "127.0.0.1", "--no-ui", "-p"]).arg(port.to_string());
    c
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

const TESTS: &[(&str, &[&str])] = &[("日本の首都はどこですか?", &["東京"]), ("1足す2はいくつですか?数字で答えてください。", &["3", "３", "三"])];

/// 起動して日本語で質問し、合っていて遅すぎないかを調べる。戻り値は1秒あたりの文字数。
fn try_model(exe: &Path, dir: &Path) -> Result<f64, String> {
    const PORT: u16 = 4739;
    let base = format!("http://127.0.0.1:{PORT}");
    if ureq::get(&format!("{base}/health")).timeout(Duration::from_secs(2)).call().is_ok() {
        return Err(format!("port {PORT} is already in use"));
    }
    let child = serve_command(exe, dir, PORT).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("cannot start mistral.rs: {e}"))?;
    let mut server = Server(child);
    let start = Instant::now();
    while ureq::get(&format!("{base}/health")).timeout(Duration::from_secs(2)).call().is_err() {
        if server.0.try_wait().map_err(|e| e.to_string())?.is_some() || start.elapsed() > Duration::from_secs(900) {
            return Err("mistral.rs did not start".into());
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let (mut chars, mut secs) = (0usize, 0f64);
    for (question, expected) in TESTS {
        let prompt = format!("<|im_start|>user\n{question}<|im_end|>\n<|im_start|>assistant\n");
        let t = Instant::now();
        let v: Value = ureq::post(&format!("{base}/v1/completions"))
            .timeout(Duration::from_secs(600))
            .send_json(json!({"model":"default","prompt":prompt,"max_tokens":40,"temperature":0,"stop":["<|im_end|>"]}))
            .map_err(|e| e.to_string())?
            .into_json()
            .map_err(|e| e.to_string())?;
        secs += t.elapsed().as_secs_f64();
        let reply = v["choices"][0]["text"].as_str().unwrap_or("");
        if !expected.iter().any(|w| reply.contains(w)) {
            return Err(format!("wrong answer to {question}: {}", reply.chars().take(80).collect::<String>()));
        }
        chars += reply.chars().count();
    }
    Ok(chars as f64 / secs.max(0.001))
}

pub fn command(action: &str, target: Option<Target>, noncommercial_ok: bool) -> Result<(), String> {
    let machine = detect(target)?;
    let list = candidates(machine, noncommercial_ok);
    println!("device: {:?}, RAM {} MB, virtual {} MB, {} threads", machine.target, machine.ram_mb, machine.swap_mb, machine.threads);
    if list.is_empty() {
        return Err("not enough memory for any model".into());
    }
    let chosen = home()?.join("selected");
    match action {
        "plan" => {
            for m in &list {
                println!("candidate: {} q8_0 (about {} MB, {} MB while loading)", m.dir, m.resident_mb, m.peak_mb);
            }
        }
        "install" => {
            let exe = install_binary()?;
            // 良い順に試し、正しく答えて実用の速さのものを採用する。
            let min: f64 = std::env::var("GTR_MISTRAL_MIN_CPS").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
            for m in &list {
                println!("trying {} ...", m.dir);
                match install_model(*m).and_then(|dir| try_model(&exe, &dir)) {
                    Ok(cps) if cps >= min => {
                        fs::create_dir_all(home()?).map_err(|e| e.to_string())?;
                        fs::write(&chosen, m.dir).map_err(|e| e.to_string())?;
                        println!("selected {} ({cps:.1} characters/s). Start it with: gtr mistral serve", m.dir);
                        return Ok(());
                    }
                    Ok(cps) => println!("  too slow ({cps:.1} characters/s)"),
                    Err(e) => println!("  failed: {e}"),
                }
            }
            return Err("no model passed the test".into());
        }
        _ => {
            let name = fs::read_to_string(&chosen).map_err(|_| "run `gtr mistral install --download-ok` first")?;
            let m = MODELS.iter().find(|m| m.dir == name.trim()).ok_or("unknown selected model")?;
            let status = serve_command(&install_binary()?, &models_root()?.join(m.dir), 4600).status().map_err(|e| e.to_string())?;
            if !status.success() {
                return Err(format!("mistral.rs stopped ({status})"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(target: Target, ram_mb: u64, swap_mb: u64, nc: bool) -> Option<&'static str> {
        candidates(Machine { target, ram_mb, swap_mb, threads: 4 }, nc).first().map(|m| m.dir)
    }

    #[test]
    fn each_device_gets_a_size_that_fits() {
        assert_eq!(pick(Target::Vps, 1702, 6800, true), Some("qwen2.5-1.5b-instruct"));
        assert_eq!(pick(Target::Vps, 1702, 0, false), None);
        assert_eq!(pick(Target::Pc, 32_000, 4000, true), Some("qwen2.5-3b-instruct"));
        assert_eq!(pick(Target::Pc, 32_000, 4000, false), Some("qwen2.5-1.5b-instruct"));
        assert_eq!(pick(Target::Phone, 8000, 4000, false), Some("qwen2.5-1.5b-instruct"));
        assert_eq!(pick(Target::Phone, 1500, 0, false), None);
    }

    #[test]
    fn android_has_no_native_build() {
        assert!(asset("android", "aarch64", false).is_err());
        assert!(asset("linux", "aarch64", true).unwrap().ends_with("v8_0.tar.gz"));
    }
}
