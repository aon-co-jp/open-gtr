//! gtr: a thin launcher over Codex CLI, mistral.rs and mold.
//! Nothing is bundled; each tool is installed by the user and keeps its own license.
mod auth;
mod check;
mod cloud;
mod compat;
mod convert;
mod link;
mod llm;
mod maid;
mod mistral;
mod plan;
mod plugins;
mod pubchat;
mod research;
mod router;
mod tools;
mod voice;
mod web;

use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gtr: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match plan::plan(args)? {
        plan::Action::Help => println!("{}", plan::HELP),
        plan::Action::Doctor => {
            for line in doctor() {
                println!("{line}");
            }
            println!("plugin rfold  on      fit, optimize");
            println!("plugin candle {}", plugins::LIST_CANDLE);
        }
        plan::Action::Convert { source, out, options } => convert::command(&source, &out, &options)?,
        plan::Action::Tools => println!("{}", tools::list().join("\n")),
        plan::Action::Diag => println!("{}", tools::diagnose()),
        plan::Action::Web { port } => web::serve(port)?,
        plan::Action::Start => {
            open_browser_soon("http://127.0.0.1:8199/");
            web::serve(8199)?
        }
        plan::Action::Page { port } => web::serve_page(port)?,
        plan::Action::Api { port } => web::serve_llm(port)?,
        plan::Action::Router { port } => web::serve_router(port)?,
        plan::Action::Research { stack, question } => print!("{}", research::run(&stack, &question)?),
        plan::Action::Models { args } => llm::command(&args)?,
        plan::Action::Fit { params_b, vram, ram, quant } => print!("{}", plugins::fit(params_b, vram, ram, &quant)?),
        plan::Action::Optimize { path } => println!("{}", plugins::optimize(&path)?),
        plan::Action::Plan { params_b } => print!("{}", link::plan_here(params_b)?),
        plan::Action::Bench => println!("{}", plugins::bench()?),
        plan::Action::Mistral { action, target, noncommercial_ok } => mistral::command(&action, target, noncommercial_ok)?,
        plan::Action::Check => {
            check::check(std::path::Path::new("."))??;
            println!("gtr: all checks passed");
        }
        plan::Action::Fix { rounds, search } => {
            let used = check::fix(std::path::Path::new("."), rounds, "codex", search)?;
            println!("gtr: all checks passed after {used} repair(s); review with `git diff`");
        }
        plan::Action::Edit { input, output, op } => edit(&input, &output, op)?,
        plan::Action::Exec { program, args } => {
            let status = Command::new(&program)
                .args(&args)
                .status()
                .map_err(|e| format!("cannot start {program}: {e} (run `gtr doctor`)"))?;
            if !status.success() {
                return Err(format!("{program} failed ({status})"));
            }
        }
    }
    Ok(())
}

/// Waits for the server to listen. Failure is harmless: the address is printed too.
fn open_browser_soon(url: &'static str) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let (program, first): (&str, &[&str]) = if cfg!(windows) {
            ("cmd", &["/C", "start", ""])
        } else if cfg!(target_os = "macos") {
            ("open", &[])
        } else {
            ("xdg-open", &[])
        };
        let _ = Command::new(program).args(first).arg(url).status();
    });
}

fn doctor() -> Vec<String> {
    [
        ("codex", "coding agent"),
        ("goose", "second coding agent"),
        ("mistralrs", "local LLM and speech"),
        ("mold", "image, video, 3D"),
        ("curl", "audio requests"),
        ("nvidia-smi", "NVIDIA GPU"),
    ]
    .into_iter()
    .map(|(program, what)| {
        let found = Command::new(program)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        format!("{:<11} {:<8} {what}", program, if found { "ok" } else { "missing" })
    })
    .collect()
}

fn edit(input: &str, output: &str, op: plan::Op) -> Result<(), String> {
    if std::path::Path::new(output).exists() {
        return Err(format!("{output} already exists"));
    }
    let img = image::open(input).map_err(|e| format!("{input}: {e}"))?;
    let out = match op {
        plan::Op::Convert => img,
        plan::Op::Gray => img.grayscale(),
        plan::Op::Resize(w, h) => img.resize(w, h, image::imageops::FilterType::Lanczos3),
    };
    out.save(output).map_err(|e| format!("{output}: {e}"))
}
