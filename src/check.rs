//! `gtr check` runs a project's own build and tests; `gtr fix` lets Codex repair
//! failures and checks again, so success is measured and not taken from the agent.
use crate::plan::codex_fix;
use std::path::Path;
use std::process::{Command, Stdio};

const TAIL: usize = 4000;

/// Commands for the project in `dir`, chosen by the files it has.
pub fn steps(dir: &Path) -> Vec<(&'static str, &'static [&'static str])> {
    let has = |f: &str| dir.join(f).is_file();
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let python = if cfg!(windows) { "python" } else { "python3" };
    let mut v: Vec<(&'static str, &'static [&'static str])> = Vec::new();
    if has("Cargo.toml") {
        v.push(("cargo", &["test", "--quiet"]));
    }
    if has("package.json") {
        v.push((npm, &["test", "--silent"]));
    }
    if has("pyproject.toml") || has("requirements.txt") {
        v.push((python, &["-m", "pytest", "-q"]));
    }
    if has("go.mod") {
        v.push(("go", &["test", "./..."]));
    }
    v
}

fn tail(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    let skip = s.chars().count().saturating_sub(TAIL);
    s.chars().skip(skip).collect()
}

/// WSL often puts the Windows npm on PATH. It cannot run scripts in a Linux folder.
fn windows_npm(path: &std::ffi::OsStr) -> bool {
    !cfg!(windows) && std::env::split_paths(path).map(|d| d.join("npm")).find(|p| p.is_file()).is_some_and(|p| p.starts_with("/mnt/"))
}

/// Ok when every step passes, otherwise the failing command and the end of its output.
pub fn check(dir: &Path) -> Result<Result<(), String>, String> {
    let steps = steps(dir);
    if steps.is_empty() {
        return Err("no Cargo.toml, package.json, pyproject.toml, requirements.txt or go.mod here".into());
    }
    for (program, args) in steps {
        if program == "npm" && std::env::var_os("PATH").is_some_and(|p| windows_npm(&p)) {
            return Err("this npm is the Windows one and cannot test a Linux folder; install Node.js inside WSL".into());
        }
        println!("gtr: {program} {}", args.join(" "));
        let out = Command::new(program)
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot start {program}: {e}"))?;
        if !out.status.success() {
            let log = format!("{}\n{}", tail(&out.stdout), tail(&out.stderr));
            return Ok(Err(format!("$ {program} {}\n{log}", args.join(" "))));
        }
    }
    Ok(Ok(()))
}

/// Up to `rounds` repairs. Returns how many were needed.
pub fn fix(dir: &Path, rounds: u32, agent: &str, search: bool) -> Result<u32, String> {
    for round in 0..=rounds {
        let Err(log) = check(dir)? else { return Ok(round) };
        if round == rounds {
            return Err(format!("still failing after {rounds} rounds:\n{log}"));
        }
        println!("gtr: failed, asking Codex (round {} of {rounds})", round + 1);
        let status = Command::new(agent)
            .args(codex_fix(&log, search.then(|| crate::link::search(&log)).flatten().as_deref()))
            .current_dir(dir)
            .stdin(Stdio::null())
            .status()
            .map_err(|e| format!("cannot start {agent}: {e} (run `gtr doctor`)"))?;
        if !status.success() {
            return Err(format!("{agent} failed ({status})"));
        }
    }
    unreachable!("the last round returns")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("gtr-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn steps_follow_the_project_files() {
        let d = temp("steps");
        assert!(check(&d).is_err());
        std::fs::write(d.join("go.mod"), "module m").unwrap();
        assert_eq!(steps(&d)[0].0, "go");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn fix_checks_again_after_the_agent() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("fix");
        std::fs::write(d.join("package.json"), r#"{"scripts":{"test":"test -f fixed"}}"#).unwrap();
        if Command::new("npm").arg("--version").output().is_err() || std::env::var_os("PATH").is_some_and(|p| windows_npm(&p)) {
            return;
        }
        let script = |name: &str, body: &str| {
            let p = d.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.to_str().unwrap().to_string()
        };
        let idle = script("idle", "exit 0");
        assert!(fix(&d, 1, &idle, false).unwrap_err().starts_with("still failing"));
        let works = script("works", "touch fixed");
        assert_eq!(fix(&d, 2, &works, false), Ok(1));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
