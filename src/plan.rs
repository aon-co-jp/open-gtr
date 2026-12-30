//! Turns command line arguments into an action. No side effects, so it is testable.

pub const HELP: &str = "gtr - local coding agent and media tools
  gtr doctor                                   check installed tools
  gtr serve <model> --download-ok              start mistral.rs on localhost:1234
  gtr code [codex args]                        Codex using the local model
  gtr image <prompt> <out.png> --model M --download-ok
  gtr video <prompt> <out.mp4> --model M --download-ok
  gtr model3d <in.png> <out.glb> --model M --download-ok
  gtr speak <text> <out.wav>                   needs a speech model being served
  gtr transcribe <in.wav>                      needs a speech-to-text model being served
  gtr edit <in> <out> [gray | resize WxH]      2D processing, no AI";

const SERVER: &str = "http://localhost:1234/v1";

#[derive(Debug, PartialEq)]
pub enum Op {
    Convert,
    Gray,
    Resize(u32, u32),
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Help,
    Doctor,
    Edit { input: String, output: String, op: Op },
    Exec { program: String, args: Vec<String> },
}

fn exec(program: &str, args: &[&str]) -> Action {
    Action::Exec {
        program: program.into(),
        args: args.iter().map(|s| s.to_string()).collect(),
    }
}

/// A value the user gave must not be read as an option by the tool.
fn value(s: &str) -> Result<&str, String> {
    if s.starts_with('-') {
        Err(format!("value must not start with '-': {s}"))
    } else {
        Ok(s)
    }
}

struct Flags<'a> {
    rest: Vec<&'a str>,
    model: Option<&'a str>,
    download_ok: bool,
}

fn flags(args: &[String]) -> Result<Flags<'_>, String> {
    let mut f = Flags { rest: vec![], model: None, download_ok: false };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--download-ok" => f.download_ok = true,
            "--model" => f.model = Some(value(it.next().ok_or("--model needs a name")?)?),
            s => f.rest.push(value(s)?),
        }
    }
    Ok(f)
}

fn need_download_ok(ok: bool) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err("this may download a model of several GB and has its own license; add --download-ok".into())
    }
}

pub fn plan(args: &[String]) -> Result<Action, String> {
    let Some((cmd, rest)) = args.split_first() else {
        return Ok(Action::Help);
    };
    if cmd == "code" {
        // Arguments after `code` belong to Codex, so they are passed through.
        let base = format!("model_providers.mistralrs.base_url=\"{SERVER}\"");
        let mut a: Vec<String> = [
            "-c", "model=\"default\"",
            "-c", "model_provider=\"mistralrs\"",
            "-c", "model_providers.mistralrs.name=\"mistral.rs\"",
            "-c", &base,
            "-c", "model_providers.mistralrs.wire_api=\"responses\"",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        a.extend_from_slice(rest);
        return Ok(Action::Exec { program: "codex".into(), args: a });
    }
    let f = flags(rest)?;
    match (cmd.as_str(), f.rest.as_slice()) {
        ("help" | "--help" | "-h", _) => Ok(Action::Help),
        ("doctor", []) => Ok(Action::Doctor),
        ("serve", [model]) => {
            need_download_ok(f.download_ok)?;
            Ok(exec("mistralrs", &["serve", "-m", model, "--quant", "4"]))
        }
        (kind @ ("image" | "video"), [prompt, out]) => {
            need_download_ok(f.download_ok)?;
            let model = f.model.ok_or(format!("{kind} needs --model (see `mold list`)"))?;
            Ok(exec("mold", &["run", model, prompt, "-o", out]))
        }
        ("model3d", [input, out]) => {
            need_download_ok(f.download_ok)?;
            let model = f.model.ok_or("model3d needs --model (see `mold list`)")?;
            Ok(exec("mold", &["run", model, "--image", input, "-o", out]))
        }
        ("speak", [text, out]) => {
            let body = serde_json::json!({ "model": "default", "input": text, "response_format": "wav" });
            let url = format!("{SERVER}/audio/speech");
            Ok(exec("curl", &["-sSf", &url, "-H", "content-type: application/json", "--data-binary", &body.to_string(), "-o", out]))
        }
        ("transcribe", [input]) => {
            // curl reads ';' and ',' in a -F file name as options, so refuse them.
            if input.contains([';', ',', '"']) {
                return Err("rename the file: it must not contain ; , or quotes".into());
            }
            let url = format!("{SERVER}/audio/transcriptions");
            let file = format!("file=@{input}");
            Ok(exec("curl", &["-sSf", &url, "-F", &file, "--form-string", "model=default"]))
        }
        ("edit", [input, out, op @ ..]) => {
            let op = match op {
                [] => Op::Convert,
                ["gray"] => Op::Gray,
                ["resize", size] => {
                    let (w, h) = size.split_once('x').ok_or("size is WxH")?;
                    let num = |s: &str| {
                        s.parse::<u32>()
                            .ok()
                            .filter(|n| (1..=16384).contains(n))
                            .ok_or("size must be 1 to 16384")
                    };
                    Op::Resize(num(w)?, num(h)?)
                }
                _ => return Err("edit: gray or resize WxH".into()),
            };
            Ok(Action::Edit { input: input.to_string(), output: out.to_string(), op })
        }
        _ => Err("unknown command or wrong arguments (gtr help)".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &[&str]) -> Result<Action, String> {
        plan(&s.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn downloads_need_permission() {
        assert!(p(&["serve", "Qwen/Qwen3-4B"]).is_err());
        assert!(p(&["image", "a cat", "c.png", "--model", "m"]).is_err());
        assert_eq!(
            p(&["image", "a cat", "c.png", "--model", "m", "--download-ok"]),
            Ok(exec("mold", &["run", "m", "a cat", "-o", "c.png"]))
        );
    }

    #[test]
    fn values_cannot_become_options() {
        assert!(p(&["image", "--evil", "c.png", "--model", "m", "--download-ok"]).is_err());
        assert!(p(&["transcribe", "a.wav;type=x"]).is_err());
    }

    #[test]
    fn code_passes_arguments_to_codex() {
        let Ok(Action::Exec { program, args }) = p(&["code", "--help"]) else { panic!() };
        assert_eq!(program, "codex");
        assert_eq!(args.last().unwrap(), "--help");
    }

    #[test]
    fn resize_is_bounded() {
        assert!(p(&["edit", "a.png", "b.png", "resize", "0x9"]).is_err());
        assert!(p(&["edit", "a.png", "b.png", "resize", "64x64"]).is_ok());
    }
}
