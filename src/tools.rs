//! Finds the sister projects on this PC and runs their read-only checks.
//! Nothing is installed, downloaded or changed here.
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Tool {
    name: &'static str,
    program: &'static str,
    args: &'static [&'static str],
    what: &'static str,
}

const TOOLS: [Tool; 3] = [
    Tool { name: "open-diag", program: "open-diag", args: &["check"], what: "コマ落ち・音の不調の診断 / stutter check" },
    Tool { name: "x3mem", program: "x3mem", args: &["status"], what: "仮想メモリーの状態(Linux) / virtual RAM" },
    Tool { name: "open-cuda", program: "opencuda-vulkan-info", args: &[], what: "GPU の確認 / GPU information" },
];

/// Looks next to gtr, on PATH and where the open-cuda installer puts its program.
pub fn find(program: &str) -> Option<PathBuf> {
    let file = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let installed = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join("opencuda-diag"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside
        .into_iter()
        .chain(std::env::split_paths(&path).filter(|p| p.is_absolute()))
        .chain(installed)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

fn search_running() -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], 4610));
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// Runs a tool for at most `limit` and keeps the first part of what it prints.
fn run(path: &PathBuf, args: &[&str], limit: Duration) -> String {
    let mut child = match Command::new(path).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(e) => return format!("起動できません / cannot start: {e}"),
    };
    let Some(out) = child.stdout.take() else { return "no output".into() };
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        let mut limited = out.take(8000);
        let _ = limited.read_to_end(&mut text);
        // Keep draining so that a long output cannot block the tool.
        let _ = std::io::copy(&mut limited.into_inner(), &mut std::io::sink());
        String::from_utf8_lossy(&text).trim_end().to_string()
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return reader.join().unwrap_or_default(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return "時間切れ / timed out".into();
            }
        }
    }
}

/// One line per sister project: what gtr can use here.
pub fn list() -> Vec<String> {
    let state = |on: bool, yes: &'static str| if on { yes } else { "未検出 / not found" };
    let mut lines = vec![
        "open-cpu      内蔵 / built in   CPU とメモリーの確認".to_string(),
        format!("aruaru-search {}   検索(127.0.0.1:4610)", state(search_running(), "起動中 / running")),
    ];
    lines.extend(TOOLS.iter().map(|t| format!("{:<13} {}   {}", t.name, state(find(t.program).is_some(), "あり / found"), t.what)));
    lines.push("open-directx  未対応 / not yet  呼び出せる機能がまだありません".to_string());
    lines
}

/// This PC as open-cpu sees it, then the report of every sister tool that is installed.
pub fn diagnose() -> String {
    let (ram, vram) = crate::link::memory_totals();
    let mut report = format!("{}\nRAM {ram:.1} GiB, NVIDIA VRAM {vram:.1} GiB\n", open_cpu::inventory().summary());
    for tool in &TOOLS {
        if let Some(path) = find(tool.program) {
            report.push_str(&format!("\n== {} ==\n{}\n", tool.name, run(&path, tool.args, Duration::from_secs(30))));
        }
    }
    report.push_str("\n== 連携 / tools ==\n");
    report.push_str(&list().join("\n"));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_every_sister_project() {
        let text = list().join("\n");
        for name in ["open-cpu", "aruaru-search", "open-diag", "x3mem", "open-cuda", "open-directx"] {
            assert!(text.contains(name), "{name}");
        }
        assert!(find("no-such-program-for-gtr").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_tool_is_stopped_and_long_output_is_cut() {
        let sh = PathBuf::from("/bin/sh");
        assert!(run(&sh, &["-c", "exec sleep 5"], Duration::from_millis(100)).contains("timed out"));
        assert_eq!(run(&sh, &["-c", "head -c 200000 /dev/zero | tr '\\0' a"], Duration::from_secs(20)).len(), 8000);
    }
}
