//! Uses the sister projects together: open-spec (open-cpu) measures this machine,
//! RFold sizes a model for it, and aruaru-search looks up a failing build's error.
use rfold::quant;
use std::process::Command;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const SEARCH_URL: &str = "http://127.0.0.1:4610/aruaru_search.Search/Search";

/// Free memory of the first NVIDIA GPU in GiB, 0 when there is none.
fn free_vram_gib() -> f64 {
    Command::new("nvidia-smi")
        .args(["--query-gpu=memory.free", "--format=csv,noheader,nounits"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next()?.trim().parse::<f64>().ok())
        .map_or(0.0, |mib| mib / 1024.0)
}

/// (total RAM GiB, total NVIDIA VRAM GiB or 0) of the PC that runs gtr.
pub fn memory_totals() -> (f64, f64) {
    let ram = open_cpu::memory_now().physical_total.unwrap_or(0) as f64 / GIB;
    let vram = Command::new("nvidia-smi")
        .args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next()?.trim().parse::<f64>().ok())
        .map_or(0.0, |mib| mib / 1024.0);
    (ram, vram)
}

/// The largest format whose RFold report fits (weights, KV cache and reserve).
pub fn choose(params_b: f64, vram_gib: f64, ram_gib: f64) -> Option<(&'static str, String)> {
    // Without a GPU, main memory is the only pool; RFold calls it "GPU" in the report.
    let (main, extra, note) = if vram_gib > 0.0 {
        (vram_gib, ram_gib, "")
    } else {
        // RFold keeps the embeddings outside the "GPU" pool, so leave it a tenth.
        (ram_gib * 0.9, ram_gib * 0.1, "no GPU found: the GPU line below means main memory / GPUなし: 下の「GPU」は本体メモリー\n")
    };
    quant::FORMATS.iter().find_map(|(name, _)| {
        let report = format!("{note}{}", crate::plugins::fit(params_b, main, extra, name).ok()?);
        report.contains("Fits (capacity").then_some((*name, report))
    })
}

/// `gtr plan <billion params>`: measure, choose a quantization, show the RFold report.
pub fn plan_here(params_b: f64) -> Result<String, String> {
    let ram = open_cpu::memory_now()
        .physical_available
        .ok_or("cannot read free RAM here; use `gtr fit` with your numbers")? as f64
        / GIB;
    let vram = free_vram_gib();
    let head = format!(
        "{}\nfree RAM {ram:.1} GiB, free VRAM {vram:.1} GiB\n",
        open_cpu::inventory().summary()
    );
    let Some((q, report)) = choose(params_b, vram, ram) else {
        return Err(format!("{head}{params_b}B parameters do not fit in any listed format; use a smaller model"));
    };
    Ok(format!("{head}largest format that fits: {q}\n{report}"))
}

/// The first error line without paths, assignments or long tokens, so that little
/// about the project or its secrets leaves this machine.
pub fn query_from(log: &str) -> Option<String> {
    let line = log.lines().find(|l| !l.starts_with('$') && l.to_lowercase().contains("error"))?;
    let words: Vec<&str> = line
        .split_whitespace()
        .filter(|w| w.len() <= 30 && !w.contains(['/', '\\', '=', '@']))
        .collect();
    let q: String = words.join(" ").chars().take(120).collect();
    (!q.is_empty()).then_some(q)
}

fn hits(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let text: String = v["results"]
        .as_array()?
        .iter()
        .take(5)
        .map(|h| {
            let s = |k: &str| h[k].as_str().unwrap_or("").chars().take(300).collect::<String>();
            format!("- {} <{}> {}\n", s("title"), s("link"), s("snippet"))
        })
        .collect();
    (!text.is_empty()).then_some(text)
}

/// Asks a running aruaru-search. A failure only means the repair goes on without notes.
pub fn search(log: &str) -> Option<String> {
    let q = query_from(log)?;
    println!("gtr: searching for: {q}");
    let body = serde_json::json!({ "q": q, "n": 5 }).to_string();
    let out = Command::new("curl")
        .args(["-sSf", "--max-time", "20", SEARCH_URL, "-H", "content-type: application/json", "--data-binary", &body])
        .output()
        .ok()
        .filter(|o| o.status.success());
    let found = out.and_then(|o| hits(&String::from_utf8_lossy(&o.stdout)));
    if found.is_none() {
        println!("gtr: no search results (is aruaru-search running on 127.0.0.1:4610?)");
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_by_free_memory() {
        assert_eq!(choose(70.0, 0.0, 1.0), None);
        assert_eq!(choose(7.0, 24.0, 32.0).unwrap().0, "F16");
        let small = choose(7.0, 0.0, 7.2).unwrap();
        assert!(small.0 != "F16" && small.1.contains("Fits (capacity"));
    }

    #[test]
    fn query_drops_paths_and_secrets() {
        let q = query_from("$ cargo test\nerror[E0425]: cannot find value in /home/me/x token=abc123").unwrap();
        assert_eq!(q, "error[E0425]: cannot find value in");
        assert_eq!(query_from("all fine"), None);
    }

    #[test]
    fn reads_search_results() {
        let r = hits(r#"{"results":[{"title":"t","link":"https://x","snippet":"s"}],"warnings":[]}"#);
        assert_eq!(r.unwrap(), "- t <https://x> s\n");
        assert_eq!(hits(r#"{"results":[]}"#), None);
    }
}
