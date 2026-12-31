//! Looks up only what a question needs: GitHub (repositories and the framework's own issues),
//! a web search through aruaru-search, and the matching paragraphs of the official pages.
//! Everything fetched is untrusted data. Only the fixed addresses below are ever opened.
use crate::llm::{complete, search, setting};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

struct Stack<'a> {
    key: &'static str,
    name: &'a str,
    repos: &'static [&'static str],
    pages: &'static [&'static str],
    /// Our own frameworks have little written about them, so both Japanese and English are used.
    own: bool,
}

const fn stack(key: &'static str, name: &'static str, repos: &'static [&'static str], pages: &'static [&'static str]) -> Stack<'static> {
    Stack { key, name, repos, pages, own: false }
}

const fn own(key: &'static str, name: &'static str, repos: &'static [&'static str]) -> Stack<'static> {
    Stack { key, name, repos, pages: &[], own: true }
}

const STACKS: &[Stack<'static>] = &[
    stack("laravel", "PHP Laravel", &["laravel/framework"], &["https://laravel.com/docs", "https://laravel-news.com/"]),
    stack("fastapi", "Python FastAPI", &["fastapi/fastapi"], &["https://fastapi.tiangolo.com/"]),
    stack("rails", "Ruby on Rails", &["rails/rails"], &["https://guides.rubyonrails.org/", "https://rubyonrails.org/blog"]),
    stack("spring", "Java Spring Boot", &["spring-projects/spring-boot"], &["https://docs.spring.io/spring-boot/", "https://spring.io/blog"]),
    stack("poem", "Rust Poem", &["poem-web/poem"], &["https://docs.rs/poem/latest/poem/"]),
    stack("axum", "Rust Axum", &["tokio-rs/axum"], &["https://docs.rs/axum/latest/axum/", "https://tokio.rs/blog"]),
    stack("tauri", "Tauri", &["tauri-apps/tauri"], &["https://v2.tauri.app/", "https://v2.tauri.app/blog/"]),
    stack("flutter", "Flutter", &["flutter/flutter"], &["https://docs.flutter.dev/"]),
    stack("reactnative", "React Native", &["facebook/react-native"], &["https://reactnative.dev/docs/getting-started", "https://reactnative.dev/blog"]),
    stack("android", "Android Kotlin", &[], &["https://developer.android.com/guide"]),
    stack("swift", "iOS Swift", &["swiftlang/swift"], &["https://developer.apple.com/documentation/swiftui"]),
    own("rpoem", "RPoem", &["aon-co-jp/RPoem"]),
    own("mfastapi", "mfastapi", &["aon-co-jp/mfastapi"]),
];

pub fn keys() -> String {
    STACKS.iter().map(|s| s.key).collect::<Vec<_>>().join(" ")
}

/// Words worth looking for, without paths, addresses, assignments or long tokens,
/// so that little about a project or its secrets leaves this machine.
fn words(question: &str) -> Vec<String> {
    question
        .split(|c: char| c.is_whitespace() || "、。?？!！「」『』,".contains(c))
        .filter(|w| (2..=40).contains(&w.chars().count()) && !w.contains(['/', '\\', '=', '@']))
        .take(8)
        .map(str::to_string)
        .collect()
}

/// English keywords. Asks the local model when the question is not English; without it,
/// the English words already in the question are used.
fn english(question: &str) -> Vec<String> {
    if question.is_ascii() {
        return words(question);
    }
    let prompt = format!("Reply with only 2 to 6 English search keywords for this programming question:\n{}", words(question).join(" "));
    let found = complete(&prompt, 60).ok().map(|a| words(&a.lines().next().unwrap_or("").replace(['"', '*'], " ")));
    let ascii = |w: Vec<String>| w.into_iter().filter(|w| w.is_ascii()).collect::<Vec<_>>();
    match found.map(ascii) {
        Some(w) if !w.is_empty() => w,
        _ => ascii(question.split(|c: char| !(c.is_ascii_alphanumeric() || "_-.:".contains(c))).filter(|w| w.len() > 1).map(str::to_string).collect()),
    }
}

fn get(url: &str, github: bool) -> Result<String, String> {
    let mut request = ureq::get(url).timeout(Duration::from_secs(20)).set("user-agent", "open-gtr");
    let token = setting("GTR_GITHUB_TOKEN", "");
    if github && !token.is_empty() {
        request = request.set("authorization", &format!("Bearer {token}"));
    }
    // The error is reduced to the status, so that no header can show up in it.
    let response = request.call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        _ => "no connection".into(),
    })?;
    let mut text = String::new();
    response.into_reader().take(3 << 20).read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

fn short(s: &str, n: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect()
}

fn github(kind: &str, q: &str) -> Result<Vec<String>, String> {
    let mut url = String::from("https://api.github.com/search/");
    url.push_str(kind);
    url.push_str("?per_page=4&q=");
    url.extend(q.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }));
    let v: Value = serde_json::from_str(&get(&url, true)?).map_err(|e| e.to_string())?;
    Ok(v["items"].as_array().map(|a| {
        a.iter().map(|i| {
            let text = |k: &str| i[k].as_str().unwrap_or("");
            let title = if kind == "issues" { text("title") } else { text("full_name") };
            let note = if kind == "issues" { text("body") } else { text("description") };
            format!("- {} <{}> {}", short(title, 120), text("html_url"), short(note, 200))
        }).collect()
    }).unwrap_or_default())
}

/// The visible text of a page, one block per line.
fn visible(html: &str) -> Vec<String> {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let lower: String = rest.chars().take(8).collect::<String>().to_ascii_lowercase();
        let skip = ["script", "style"].iter().find(|t| lower[1..].starts_with(**t));
        let end = match skip {
            Some(t) => rest.find(&format!("</{t}")).map(|i| i + rest[i..].find('>').unwrap_or(0)),
            None => rest.find('>'),
        };
        let Some(end) = end else { rest = ""; break };
        if ["<p", "</p", "<li", "<h", "</h", "<br", "<tr", "</div", "<pre"].iter().any(|t| lower.starts_with(t)) {
            out.push('\n');
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    let out = out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", " ").replace("&amp;", "&");
    out.lines().map(|l| short(l, 300)).filter(|l| l.len() > 20).collect()
}

/// Only the blocks that mention most of the words, at most five.
fn relevant(lines: Vec<String>, words: &[String]) -> Vec<String> {
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut scored: Vec<(usize, usize, String)> = lines
        .into_iter()
        .enumerate()
        .map(|(i, l)| (lower.iter().filter(|w| l.to_lowercase().contains(w.as_str())).count(), i, l))
        .filter(|x| x.0 > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.dedup_by(|a, b| a.2 == b.2);
    scored.into_iter().take(5).map(|x| format!("- {}", x.2)).collect()
}

fn web(q: &str) -> Result<Vec<String>, String> {
    let v = search(q, 5)?;
    Ok(v["results"].as_array().map(|a| {
        a.iter().take(5).map(|h| {
            let s = |k: &str| short(h[k].as_str().unwrap_or(""), 300);
            format!("- {} <{}> {}", s("title"), s("link"), s("snippet"))
        }).collect()
    }).unwrap_or_default())
}

fn section(out: &mut String, title: &str, found: Result<Vec<String>, String>) {
    match found {
        Ok(lines) if !lines.is_empty() => out.push_str(&format!("\n## {title}\n{}\n", lines.join("\n"))),
        Ok(_) => {}
        Err(e) => out.push_str(&format!("\n## {title}\n(could not look up: {e})\n")),
    }
}

/// A short report for one framework.
pub fn run(key: &str, question: &str) -> Result<String, String> {
    // Any other language or framework: GitHub and web search only, no address is made up from the name.
    let named = !key.is_empty() && key.len() <= 30 && key.chars().all(|c| c.is_alphanumeric() || "+#.-_".contains(c));
    let other = Stack { key: "", name: key, repos: &[], pages: &[], own: false };
    let stack = match STACKS.iter().find(|s| s.key == key) {
        Some(s) => s,
        None if named => &other,
        None => return Err(format!("give a language or framework name, such as: {}", keys())),
    };
    let en = english(question);
    let original = words(question);
    if en.is_empty() && original.is_empty() {
        return Err("give a question".into());
    }
    // (query words, language label)
    let mut queries = vec![(en.clone(), "English")];
    if stack.own && !question.is_ascii() {
        queries.push((original.clone(), "日本語"));
    }
    let mut out = format!("# {}: {}\n", stack.name, short(question, 200));
    let mut found = false;
    let japanese = (!stack.own && !question.is_ascii()).then_some((original, "日本語"));
    for (i, (w, language)) in queries.iter().chain(japanese.iter()).enumerate() {
        // Japanese is the fallback: only when English found nothing.
        if w.is_empty() || (i >= queries.len() && found) {
            continue;
        }
        let q = w.iter().take(5).cloned().collect::<Vec<_>>().join(" ");
        for repo in stack.repos {
            section(&mut out, &format!("GitHub issues of {repo} ({language})"), github("issues", &format!("repo:{repo} is:issue {q}")));
        }
        let name = stack.name.rsplit(' ').next().unwrap_or(stack.name);
        section(&mut out, &format!("GitHub repositories ({language})"), github("repositories", &format!("{name} {q}")));
        let results = web(&format!("{} {q}", stack.name));
        found |= results.as_ref().is_ok_and(|r| !r.is_empty());
        section(&mut out, &format!("Web search via aruaru-search ({language})"), results);
    }
    for page in stack.pages {
        section(&mut out, &format!("Official: {page}"), get(page, false).map(|html| relevant(visible(&html), &en)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_what_the_question_needs() {
        assert_eq!(words("cookie の設定 /home/me/x token=abc a@b.jp"), ["cookie", "の設定"]);
        let page = "<html><style>p{}</style><p>How to set a <b>cookie</b> in a handler.</p><script>cookie()</script><p>Something else entirely here.</p></html>";
        assert_eq!(relevant(visible(page), &["Cookie".into()]), ["- How to set a cookie in a handler."]);
        assert!(run("../x", "x y").is_err());
        for k in ["laravel", "fastapi", "rails", "spring", "poem", "axum", "rpoem", "tauri", "flutter", "android", "swift"] {
            assert!(keys().contains(k));
        }
    }
}
