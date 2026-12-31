//! Converts between office documents, web pages, PDF and images on this PC.
//! The work is done by LibreOffice, Ghostscript and Chrome or Edge, which the user installs.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const PAPERS: [&str; 7] = ["keep", "a3", "a4", "a5", "b4", "b5", "letter"];
/// Heights for pictures and video, given in place of a paper size.
pub const SIZES: [&str; 4] = ["2160p", "1080p", "720p", "480p"];
pub const IMAGES: [&str; 6] = ["png", "jpg", "webp", "bmp", "gif", "tiff"];
pub const AUDIO: [&str; 6] = ["mp3", "wav", "flac", "m4a", "ogg", "opus"];
pub const VIDEO: [&str; 5] = ["mp4", "mkv", "webm", "mov", "avi"];
pub const DPIS: [u32; 5] = [72, 96, 150, 300, 600];
/// UTF-8, comma separated; the 13th setting keeps "=..." as text, never a formula.
const CSV_FILTER: &str = "CSV:44,34,76,1,,0,false,true,false,false,false,0,false";
const OFFICE: [&str; 10] = ["docx", "doc", "odt", "rtf", "txt", "xlsx", "xls", "ods", "csv", "pptx"];

#[derive(Debug, PartialEq, Clone)]
pub struct Options {
    /// One of `PAPERS`; "keep" leaves the page size of the source.
    pub paper: String,
    /// Resolution of images, and of the pictures inside a resized PDF.
    pub dpi: u32,
    /// The page to turn into an image, from 1.
    pub page: u32,
}

impl Default for Options {
    fn default() -> Self {
        Options { paper: "keep".into(), dpi: 150, page: 1 }
    }
}

impl Options {
    pub fn check(&self) -> Result<(), String> {
        if !PAPERS.contains(&self.paper.as_str()) && !SIZES.contains(&self.paper.as_str()) {
            return Err(format!("size must be one of {}, {}", PAPERS.join(", "), SIZES.join(", ")));
        }
        if !DPIS.contains(&self.dpi) {
            return Err("dpi must be 72, 96, 150, 300 or 600".into());
        }
        if !(1..=10000).contains(&self.page) {
            return Err("bad page number".into());
        }
        Ok(())
    }
}

pub fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// The first of the names that is on this PC.
fn program(names: &[&str], fixed: &[PathBuf], how: &str) -> Result<PathBuf, String> {
    names
        .iter()
        .find_map(|n| crate::tools::find(n))
        .or_else(|| fixed.iter().find(|p| p.is_file()).cloned())
        .ok_or_else(|| format!("{how} を入れてください / please install {how}"))
}

fn windows_dirs() -> Vec<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect()
}

fn soffice() -> Result<PathBuf, String> {
    let mut fixed: Vec<PathBuf> = windows_dirs().iter().map(|d| d.join("LibreOffice/program/soffice.exe")).collect();
    fixed.push("/Applications/LibreOffice.app/Contents/MacOS/soffice".into());
    program(&["soffice", "libreoffice"], &fixed, "LibreOffice")
}

fn ghostscript() -> Result<PathBuf, String> {
    let mut fixed = vec![PathBuf::from("/opt/homebrew/bin/gs"), PathBuf::from("/usr/local/bin/gs")];
    for dir in windows_dirs() {
        if let Ok(versions) = std::fs::read_dir(dir.join("gs")) {
            fixed.extend(versions.flatten().map(|v| v.path().join("bin").join("gswin64c.exe")));
        }
    }
    program(&["gswin64c", "gs"], &fixed, "Ghostscript")
}

fn browser() -> Result<PathBuf, String> {
    let mut fixed: Vec<PathBuf> = windows_dirs()
        .iter()
        .flat_map(|d| [d.join("Google/Chrome/Application/chrome.exe"), d.join("Microsoft/Edge/Application/msedge.exe")])
        .collect();
    fixed.push("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
    program(&["google-chrome", "chromium", "chromium-browser", "microsoft-edge"], &fixed, "Chrome または Edge")
}

fn run(command: Command) -> Result<(), String> {
    run_for(command, 180)
}

fn run_for(mut command: Command, seconds: u64) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {name}: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("{name} failed ({status})")),
            Ok(None) if start.elapsed() < Duration::from_secs(seconds) => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} timed out"));
            }
        }
    }
}

/// A private working folder, removed when dropped.
pub struct Work(pub PathBuf);

impl Work {
    pub fn new() -> Result<Work, String> {
        let mut random = [0u8; 12];
        getrandom::getrandom(&mut random).map_err(|e| e.to_string())?;
        let name: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let path = std::env::temp_dir().join(format!("gtr-convert-{name}"));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path).map_err(|e| e.to_string())?;
        Ok(Work(path))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23");
    format!("file:///{}", text.trim_start_matches('/'))
}

/// LibreOffice writes `<input name>.<to>` into the working folder.
fn office(input: &Path, to: &str, infilter: Option<&str>, work: &Path) -> Result<PathBuf, String> {
    let mut command = Command::new(soffice()?);
    // Its own profile, so that a running LibreOffice does not swallow the request.
    command.arg(format!("-env:UserInstallation={}", file_url(&work.join("profile"))));
    command.arg("--headless");
    if let Some(filter) = infilter {
        command.arg(format!("--infilter={filter}"));
    }
    command.arg("--convert-to").arg(to).arg("--outdir").arg(work).arg(input);
    run(command)?;
    let made = work.join(input.file_stem().ok_or("bad file name")?).with_extension(to);
    if !made.is_file() {
        return Err("LibreOffice could not convert this file".into());
    }
    Ok(made)
}

fn print_page(source: &str, work: &Path) -> Result<PathBuf, String> {
    let out = work.join("page.pdf");
    let mut command = Command::new(browser()?);
    command.args(["--headless", "--disable-gpu", "--no-first-run", "--no-pdf-header-footer"]);
    command.arg(format!("--user-data-dir={}", work.join("browser").display()));
    command.arg(format!("--print-to-pdf={}", out.display()));
    command.arg(source);
    run(command)?;
    if !out.is_file() {
        return Err("the browser could not print this page".into());
    }
    Ok(out)
}

fn gs(work_out: &Path) -> Result<Command, String> {
    let mut command = Command::new(ghostscript()?);
    let mut output = std::ffi::OsString::from("-sOutputFile=");
    // '%' starts a page number pattern in Ghostscript.
    output.push(work_out.to_string_lossy().replace('%', "%%"));
    command.args(["-dSAFER", "-dBATCH", "-dNOPAUSE", "-q"]).arg(output);
    Ok(command)
}

/// Scales every page to the chosen paper and reduces pictures to the chosen resolution.
fn resize(pdf: &Path, options: &Options, work: &Path) -> Result<PathBuf, String> {
    if !PAPERS[1..].contains(&options.paper.as_str()) {
        return Ok(pdf.to_path_buf());
    }
    let out = work.join("resized.pdf");
    let mut command = gs(&out)?;
    command.args(["-sDEVICE=pdfwrite", "-dFIXEDMEDIA", "-dPDFFitPage"]);
    let paper = match options.paper.as_str() {
        "b4" => "jisb4",
        "b5" => "jisb5",
        other => other,
    };
    command.arg(format!("-sPAPERSIZE={paper}"));
    for kind in ["Color", "Gray", "Mono"] {
        command.arg(format!("-dDownsample{kind}Images=true")).arg(format!("-d{kind}ImageResolution={}", options.dpi));
    }
    command.arg(pdf);
    run(command)?;
    Ok(out)
}

/// Text in columns (two or more spaces apart) as CSV. Every cell is quoted.
fn csv_from_text(text: &str) -> String {
    let mut csv = String::new();
    for line in text.lines() {
        let line = line.replace('\u{3000}', "  ").replace('\t', "  ");
        let cells: Vec<String> = line
            .split("  ")
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(|c| format!("\"{}\"", c.replace('"', "\"\"").replace('\u{c}', "")))
            .collect();
        csv.push_str(&cells.join(","));
        csv.push('\n');
    }
    csv
}

/// Tables from a PDF with text in it. Scanned pages have no text and would need OCR.
fn pdf_to_xlsx(pdf: &Path, work: &Path) -> Result<PathBuf, String> {
    let text_file = work.join("text.txt");
    let mut command = gs(&text_file)?;
    command.arg("-sDEVICE=txtwrite").arg(pdf);
    run(command)?;
    let text = std::fs::read_to_string(&text_file).map_err(|e| e.to_string())?;
    if text.trim().is_empty() {
        return Err("文字がありません(画像だけのPDFは未対応) / no text in this PDF (scans are not supported)".into());
    }
    let csv = work.join("table.csv");
    std::fs::write(&csv, csv_from_text(&text)).map_err(|e| e.to_string())?;
    office(&csv, "xlsx", Some(CSV_FILTER), work)
}

fn ffmpeg() -> Result<PathBuf, String> {
    let fixed = [PathBuf::from("/opt/homebrew/bin/ffmpeg"), PathBuf::from("/usr/local/bin/ffmpeg")];
    program(&["ffmpeg"], &fixed, "FFmpeg")
}

/// Pictures, sound and video, including the sound of a video.
fn media(input: &Path, from: &str, to: &str, options: &Options, work: &Path) -> Result<PathBuf, String> {
    let picture = |e: &str| IMAGES.contains(&e) || e == "jpeg" || e == "tif";
    let audio = |e: &str| AUDIO.contains(&e) || e == "aac" || e == "wma" || e == "aiff";
    let video = |e: &str| VIDEO.contains(&e) || e == "m4v" || e == "wmv" || e == "flv" || e == "mpg" || e == "ts";
    let allowed = (picture(from) && IMAGES.contains(&to))
        || (from == "gif" && VIDEO.contains(&to))
        || (audio(from) && AUDIO.contains(&to))
        || (video(from) && (VIDEO.contains(&to) || AUDIO.contains(&to) || IMAGES.contains(&to)));
    if !allowed {
        return Err(format!("cannot convert .{from} to .{to}"));
    }
    let out = work.join(format!("media.{to}"));
    let mut command = Command::new(ffmpeg()?);
    // Only local files: a crafted input must not make FFmpeg open addresses.
    command.args(["-nostdin", "-y", "-v", "error", "-protocol_whitelist", "file,pipe", "-i"]).arg(input);
    if AUDIO.contains(&to) {
        command.arg("-vn");
    } else {
        let mut filters = Vec::new();
        if let Some(height) = options.paper.strip_suffix('p').filter(|h| h.parse::<u32>().is_ok()) {
            filters.push(format!("scale=-2:{height}"));
        }
        if VIDEO.contains(&to) {
            // Most players need even sizes and 4:2:0 colour.
            filters.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string());
            filters.push("format=yuv420p".to_string());
        }
        if !filters.is_empty() {
            command.arg("-vf").arg(filters.join(","));
        }
        if IMAGES.contains(&to) && to != "gif" {
            command.args(["-frames:v", "1"]);
        }
    }
    command.arg(&out);
    run_for(command, 1800)?;
    if !out.is_file() {
        return Err("FFmpeg could not convert this file".into());
    }
    Ok(out)
}

/// Makes `<something>.<to>` inside the working folder from a file or a web address.
pub fn convert(source: &str, to: &str, options: &Options, work: &Path) -> Result<PathBuf, String> {
    if to == "txt" {
        // The text of a document or web page, to attach it to a request.
        let pdf = if extension(Path::new(source)) == "pdf" { PathBuf::from(source) } else { convert(source, "pdf", &Options::default(), work)? };
        let out = work.join("text.txt");
        let mut command = gs(&out)?;
        command.arg("-sDEVICE=txtwrite").arg(&pdf);
        run(command)?;
        return Ok(out);
    }
    options.check()?;
    if source.starts_with("http://") || source.starts_with("https://") {
        if to != "pdf" {
            return Err("a web page can only become a PDF".into());
        }
        return resize(&print_page(source, work)?, options, work);
    }
    // An absolute path cannot be read as an option by the tools.
    let input = std::path::absolute(source).map_err(|e| e.to_string())?;
    if !input.is_file() {
        return Err(format!("no such file: {source}"));
    }
    let from = extension(&input);
    let is_office = OFFICE.contains(&from.as_str());
    match (from.as_str(), to) {
        ("png" | "jpg" | "jpeg", "pdf") => resize(&office(&input, "pdf", None, work)?, options, work),
        ("html" | "htm", "pdf") => resize(&print_page(&file_url(&input), work)?, options, work),
        (_, "pdf") if is_office => resize(&office(&input, "pdf", (from == "csv").then_some(CSV_FILTER), work)?, options, work),
        ("pdf", "pdf") => resize(&input, options, work),
        ("pdf", "docx" | "html") => office(&input, to, Some("writer_pdf_import"), work),
        ("pdf", "xlsx") => pdf_to_xlsx(&input, work),
        ("pdf", "png" | "jpg") => {
            let pdf = resize(&input, options, work)?;
            let out = work.join(format!("page.{to}"));
            let mut command = gs(&out)?;
            command.arg(if to == "png" { "-sDEVICE=png16m" } else { "-sDEVICE=jpeg" });
            command.arg(format!("-r{}", options.dpi));
            command.arg(format!("-dFirstPage={}", options.page)).arg(format!("-dLastPage={}", options.page));
            command.arg(pdf);
            run(command)?;
            if !out.is_file() {
                return Err("there is no such page".into());
            }
            Ok(out)
        }
        _ => media(&input, &from, to, options, work),
    }
}

/// `gtr convert <file or URL> <out file>`.
pub fn command(source: &str, out: &str, options: &Options) -> Result<(), String> {
    let out = Path::new(out);
    if out.exists() {
        return Err(format!("{} already exists", out.display()));
    }
    let work = Work::new()?;
    let made = convert(source, &extension(out), options, &work.0)?;
    std::fs::copy(&made, out).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_and_formats_are_checked() {
        let work = Work::new().unwrap();
        let bad = Options { dpi: 9999, ..Options::default() };
        assert!(convert("a.pdf", "png", &bad, &work.0).is_err());
        assert!(convert("https://example.com", "docx", &Options::default(), &work.0).is_err());
        assert!(convert("no-such.docx", "pdf", &Options::default(), &work.0).is_err());
        let dir = work.0.clone();
        drop(work);
        assert!(!dir.exists());
    }

    #[test]
    fn columns_become_quoted_cells() {
        assert_eq!(csv_from_text("name   price\n=1+1  say \"hi\""), "\"name\",\"price\"\n\"=1+1\",\"say \"\"hi\"\"\"\n");
    }
}
