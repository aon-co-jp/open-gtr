//! The rest of the aruaru-llm methods that other projects call (`gtr api` only).
use crate::llm::{call, chat_model, complete, cosine, embeddings, ollama, search, setting, text};
use base64::Engine;
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

type Answer = Result<Value, (bool, String)>;

fn bad(e: impl Into<String>) -> (bool, String) {
    (true, e.into())
}
fn down(e: impl Into<String>) -> (bool, String) {
    (false, e.into())
}

fn media_search(q: &str, n: u64) -> Result<Value, String> {
    let url = setting("GTR_SEARCH_URL", "http://127.0.0.1:4610/aruaru_search.Search/Search");
    let base = url.rsplit_once('/').map_or(url.as_str(), |(head, _)| head);
    ureq::post(&format!("{base}/MediaSearch"))
        .timeout(std::time::Duration::from_secs(40))
        .send_json(json!({"q": q, "n": n}))
        .map_err(|e| format!("aruaru-search did not answer: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())
}

pub fn handle(method: &str, request: &Value) -> Answer {
    match method {
        "Runtime" => Ok(json!({"engine": chat_model(), "server": "open-gtr"})),
        "ChatProvidersCompletePriority" => {
            let prompt = text(request, "prompt", 60_000).map_err(bad)?;
            let answer = complete(prompt, 2048).map_err(down)?;
            Ok(json!({"reply": {"text": answer, "provider": "local", "model": chat_model()}}))
        }
        "Classify" => classify(request),
        "QwenSelect" => {
            let model = qwen_tag(request).map_err(bad)?;
            // An empty generate call fails when the model is not installed.
            call("/chat/completions", json!({"model": model, "messages": [{"role": "user", "content": "ok"}], "max_tokens": 1, "stream": false})).map_err(down)?;
            crate::llm::select(&model);
            Ok(json!({"selected": model}))
        }
        "QwenInstall" => {
            let model = qwen_tag(request).map_err(bad)?;
            // Downloads gigabytes, so the owner of this PC has to allow it once.
            if setting("GTR_ALLOW_DOWNLOAD", "") != "1" {
                return Err(down(format!("downloads are off: run `gtr models install {model} --download-ok` or set GTR_ALLOW_DOWNLOAD=1")));
            }
            ollama(&["pull", &model]).map_err(down)?;
            Ok(json!({"installed": model}))
        }
        "SearchRaw" => {
            if request["source"].as_str() == Some("youtube") {
                return Err(bad("youtube search is not provided"));
            }
            let q = text(request, "query", 300).map_err(bad)?;
            let n = request["max_results"].as_u64().unwrap_or(5).clamp(1, 20);
            search(q, n).map_err(down)
        }
        "MediaSearch" => {
            // aruaru-search keeps to public domain and CC0 / CC BY(-SA) sources here.
            let q = text(request, "q", 300).map_err(bad)?;
            let n = request["n"].as_u64().unwrap_or(10).clamp(1, 30);
            media_search(q, n).map_err(down)
        }
        "KnowledgeSearch" => {
            // One JSON object per line. Without a file there is simply no knowledge.
            let words = request["q"].as_str().unwrap_or("").to_lowercase();
            let file = setting("GTR_KNOWLEDGE", "knowledge/digest.jsonl");
            let items: Vec<Value> = std::fs::read_to_string(file)
                .unwrap_or_default()
                .lines()
                .filter(|l| words.is_empty() || l.to_lowercase().contains(&words))
                .filter_map(|l| serde_json::from_str(l).ok())
                .take(if words.is_empty() { 5000 } else { 10 })
                .collect();
            Ok(json!({"count": items.len(), "items": items}))
        }
        "Ocr" => ocr(request),
        _ => Err(bad("open-gtr does not provide this method")),
    }
}

/// `qwen2.5-0.5b-instruct` (aruaru-llm id) or `qwen2.5:0.5b` (Ollama tag).
fn qwen_tag(request: &Value) -> Result<String, String> {
    let id = text(request, "id", 80)?;
    let id = id.strip_suffix("-instruct").unwrap_or(id);
    let tag = match id.rsplit_once('-') {
        Some((family, size)) if !id.contains(':') => format!("{family}:{size}"),
        _ => id.to_string(),
    };
    if !tag.starts_with("qwen") || !crate::llm::model_name_ok(&tag) {
        return Err("only Qwen models".into());
    }
    Ok(tag)
}

fn classify(request: &Value) -> Answer {
    let list = |key: &str| -> Vec<String> {
        request[key].as_array().map(|a| a.iter().filter_map(Value::as_str).map(|s| s.chars().take(400).collect()).collect()).unwrap_or_default()
    };
    let (items, categories) = (list("items"), list("categories"));
    if categories.is_empty() || categories.len() > 100 || items.len() > 500 {
        return Err(bad("give 1 to 100 categories and at most 500 items"));
    }
    if items.is_empty() {
        return Ok(json!({"results": [], "engine": "none"}));
    }
    let mut input = categories.clone();
    input.extend(items.iter().cloned());
    let (vectors, engine) = embeddings(input).map_err(down)?;
    let (cats, rest) = vectors.split_at(categories.len());
    let results: Vec<Value> = items
        .iter()
        .zip(rest)
        .map(|(item, v)| {
            let (best, score) = cats.iter().enumerate().map(|(i, c)| (i, cosine(c, v))).fold((0, f64::MIN), |a, b| if b.1 > a.1 { b } else { a });
            json!({"item": item, "category": categories[best], "score": score})
        })
        .collect();
    Ok(json!({"results": results, "engine": engine}))
}

/// Lines of one page from `tesseract ... tsv`.
fn tsv_lines(tsv: &str) -> Vec<Value> {
    let mut lines: Vec<(String, String, Vec<f64>)> = Vec::new();
    for row in tsv.lines().skip(1) {
        let c: Vec<&str> = row.split('\t').collect();
        if c.len() < 12 || c[0] != "5" || c[11].trim().is_empty() {
            continue;
        }
        let key = c[1..5].join(".");
        let conf = c[10].parse().unwrap_or(0.0);
        match lines.last_mut() {
            Some(l) if l.0 == key => {
                // Japanese and Chinese words are not separated by spaces.
                if l.1.ends_with(|ch: char| ch.is_ascii()) && c[11].starts_with(|ch: char| ch.is_ascii()) {
                    l.1.push(' ');
                }
                l.1.push_str(c[11]);
                l.2.push(conf);
            }
            _ => lines.push((key, c[11].to_string(), vec![conf])),
        }
    }
    lines.into_iter().map(|(_, text, c)| json!({"text": text, "conf": c.iter().sum::<f64>() / c.len() as f64})).collect()
}

fn ocr(request: &Value) -> Answer {
    let images: Vec<&str> = match request["images_base64"].as_array() {
        Some(a) => a.iter().filter_map(Value::as_str).collect(),
        None => request["image_base64"].as_str().into_iter().collect(),
    };
    if images.is_empty() || images.len() > 16 {
        return Err(bad("give 1 to 16 images"));
    }
    let languages: Vec<&str> = match request["languages"].as_array() {
        Some(a) => a.iter().filter_map(Value::as_str).collect(),
        None => vec!["jpn", "eng"],
    };
    if languages.is_empty() || languages.len() > 12 || !languages.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_lowercase() || c == '_')) {
        return Err(bad("bad language list"));
    }
    let mut pages = Vec::new();
    for image in images {
        let bytes = base64::engine::general_purpose::STANDARD.decode(image).map_err(|_| bad("bad base64"))?;
        let mut child = Command::new("tesseract")
            .args(["stdin", "stdout", "-l", &languages.join("+"), "tsv"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| down(format!("tesseract is not installed: {e}")))?;
        let mut input = child.stdin.take().ok_or_else(|| down("no input pipe"))?;
        let writer = std::thread::spawn(move || input.write_all(&bytes));
        let out = child.wait_with_output().map_err(|e| down(e.to_string()))?;
        let _ = writer.join();
        if !out.status.success() {
            return Err(down("tesseract could not read the image (are the language files installed?)"));
        }
        pages.push(json!({"lines": tsv_lines(&String::from_utf8_lossy(&out.stdout))}));
    }
    Ok(json!({"pages": pages, "languages": languages, "engine": "tesseract"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_lines_and_limits() {
        assert_eq!(qwen_tag(&json!({"id": "qwen2.5-0.5b-instruct"})).unwrap(), "qwen2.5:0.5b");
        assert_eq!(qwen_tag(&json!({"id": "qwen3.5:9b"})).unwrap(), "qwen3.5:9b");
        assert!(qwen_tag(&json!({"id": "llama-3b"})).is_err());
        let tsv = "h\n5\t1\t1\t1\t1\t1\t0\t0\t1\t1\t90\t日本\n5\t1\t1\t1\t1\t2\t0\t0\t1\t1\t70\t語\n5\t1\t1\t1\t2\t1\t0\t0\t1\t1\t80\tok\n";
        let lines = tsv_lines(tsv);
        assert_eq!(lines[0]["text"], "日本語");
        assert_eq!(lines[0]["conf"], 80.0);
        assert_eq!(lines.len(), 2);
        assert!(matches!(handle("Classify", &json!({"items": ["a"]})), Err((true, _))));
        assert!(matches!(handle("Ocr", &json!({"image_base64": "x", "languages": ["-x"]})), Err((true, _))));
    }
}
