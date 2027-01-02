#!/usr/bin/env python3
"""Local coding helper test: ask a model for Rust, compile, test, feed errors back.

  python3 -I coder.py --url http://127.0.0.1:4601 [--docs DIR] [--rounds 3]

Generated tests run only inside an isolated namespace (no network, /home /mnt /run hidden).
If that is not possible the code is compiled but never run.
"""
import argparse, glob, json, os, re, shutil, subprocess, tempfile, time, urllib.request

TASKS = [
    ("email", "pub fn is_email(s: &str) -> bool : one '@', non-empty name, domain contains a dot, no space character anywhere in s (neither before nor after the '@').",
     'assert!(is_email("a@b.co")); assert!(!is_email("a b@c.d")); assert!(!is_email("@b.co")); assert!(!is_email("a@bco")); assert!(!is_email("a@@b.co"));'),
    ("otp", "pub fn check_code(expected: &str, typed: &str, tries: u8) -> bool : true only if tries < 5 and typed with surrounding spaces removed equals expected.",
     'assert!(check_code("012345", " 012345 ", 0)); assert!(!check_code("012345", "12345", 0)); assert!(!check_code("012345", "012345", 5));'),
    ("escape", "pub fn escape_html(s: &str) -> String : escape &, <, >, double quote as &quot; and single quote as &#39;.",
     'assert_eq!(escape_html("<a href=\\"x\\">&\'</a>"), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;");'),
    ("fee", "pub fn price_with_fee(cost_cents: u64, percent: u64) -> u64 : add the percentage fee, rounding up to a whole cent.",
     'assert_eq!(price_with_fee(1000, 15), 1150); assert_eq!(price_with_fee(1, 15), 2); assert_eq!(price_with_fee(999, 0), 999);'),
    ("words", "pub fn top_word(text: &str) -> Option<String> : the most frequent word, lower-cased, split on non-alphanumeric characters; ties go to the alphabetically first.",
     'assert_eq!(top_word("b a B, a."), Some("a".to_string())); assert_eq!(top_word("x y y"), Some("y".to_string())); assert_eq!(top_word("  "), None);'),
]
SYSTEM = "You write Rust 2021 using only the standard library. Answer with exactly one ```rust code block containing only the requested items. No main function, no tests, no explanation."
SYSTEM += (" The code must compile: add every `use` line you need, own your data (String, Vec, HashMap<String, usize>)"
           " instead of keeping references to temporaries such as the result of to_lowercase(), and check that types match.")


def notes(docs, task, limit=1500):
    """Paragraphs of local documents that share the most words with the task."""
    if not docs:
        return ""
    words = set(re.findall(r"[a-z_]{4,}", task.lower()))
    found = []
    for path in glob.glob(os.path.join(docs, "**", "*.md"), recursive=True):
        with open(path, encoding="utf-8", errors="ignore") as f:
            for part in f.read().split("\n\n"):
                score = len(words & set(re.findall(r"[a-z_]{4,}", part.lower())))
                if score > 1:
                    found.append((score, part[:500]))
    return "\n\n".join(p for _, p in sorted(found, reverse=True))[:limit]


def ask(url, messages, temperature=0.0):
    body = json.dumps({"model": "default", "messages": messages, "max_tokens": 1500, "temperature": temperature}).encode()
    request = urllib.request.Request(url + "/v1/chat/completions", body, {"content-type": "application/json"})
    with urllib.request.urlopen(request, timeout=900) as reply:
        return json.load(reply)["choices"][0]["message"]["content"] or ""


def isolated(command):
    hide = "mount -t tmpfs none /home && mount -t tmpfs none /mnt && mount -t tmpfs none /run"
    return ["unshare", "-r", "-m", "-n", "sh", "-c", hide + ' && exec "$@"', "sh"] + command


def apply_hints(source, diagnostics):
    """Apply the fixes rustc itself suggests (like `cargo fix`). Returns the new source, or None."""
    edits = []
    for line in diagnostics.splitlines():
        try:
            d = json.loads(line)
        except ValueError:
            continue
        if d.get("level") != "error":
            continue
        # one suggestion per error: the first help that carries a replacement
        for child in d.get("children", []):
            spans = [x for x in child.get("spans", []) if x.get("suggested_replacement") is not None
                     and x.get("suggestion_applicability") in ("MachineApplicable", "MaybeIncorrect", "Unspecified")]
            if spans:
                edits += [(x["byte_start"], x["byte_end"], x["suggested_replacement"]) for x in spans]
                break
    data, limit, changed = source.encode(), None, False
    for start, end, new in sorted(set(edits), reverse=True):
        if limit is None or end <= limit:
            data, limit, changed = data[:start] + new.encode() + data[end:], start, True
    return data.decode() if changed else None


def compile_tests(work, source):
    """Compile, letting rustc's own suggestions repair the source up to 3 times."""
    command = ["rustc", "--edition", "2021", "--test", "t.rs", "-o", "t"]
    for attempt in range(4):
        with open(os.path.join(work, "t.rs"), "w") as f:
            f.write(source)
        built = subprocess.run(command + ["--error-format=json"], cwd=work, capture_output=True, text=True, timeout=120)
        if not built.returncode:
            return None
        fixed = apply_hints(source, built.stderr) if attempt < 3 else None
        if fixed is None:
            return subprocess.run(command, cwd=work, capture_output=True, text=True, timeout=120).stderr[:4000]
        source = fixed


def check(code, tests, can_run):
    work = tempfile.mkdtemp(prefix="coder-")
    try:
        errors = compile_tests(work, code + "\n#[test]\nfn t() {" + tests + "}\n")
        if errors:
            return "compile error", errors
        if not can_run:
            return "compiled only", ""
        ran = subprocess.run(isolated([os.path.join(work, "t")]), capture_output=True, text=True, timeout=20)
        return ("pass", "") if ran.returncode == 0 else ("test failed", (ran.stdout + ran.stderr)[-1500:])
    except subprocess.TimeoutExpired:
        return "timeout", "the program did not finish in time"
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--url", default="http://127.0.0.1:4601")
    p.add_argument("--docs")
    p.add_argument("--rounds", type=int, default=6)
    a = p.parse_args()
    can_run = subprocess.run(isolated(["true"]), capture_output=True).returncode == 0
    print("isolation:", "ok" if can_run else "NOT available, tests are not run", flush=True)
    passed, first = 0, 0
    for name, task, tests in TASKS:
        extra = notes(a.docs, task)
        messages = [{"role": "system", "content": SYSTEM},
                    {"role": "user", "content": (("Reference:\n" + extra + "\n\n") if extra else "") + task}]
        start, state = time.time(), "no answer"
        first_messages, last_code = list(messages), None
        temperature = 0.0
        for round_ in range(1, a.rounds + 1):
            try:
                answer = ask(a.url, messages, temperature)
            except Exception as e:
                state = "request failed: %s" % e
                break
            blocks = re.findall(r"```(?:rust)?\n(.*?)```", answer, re.S)
            code = blocks[-1] if blocks else answer
            state, error = check(code, tests, can_run)
            if state in ("pass", "compiled only"):
                break
            with open("coder-fail-%s.txt" % name, "w", encoding="utf-8") as f:
                f.write(code + "\n---- " + state + " ----\n" + error)
            if code == last_code:  # the same answer again: start over with more variety
                messages, temperature, last_code = list(first_messages), min(temperature + 0.3, 0.9), None
                # keep what was learned: the fresh attempt must know what the old answer got wrong
                messages[-1] = {"role": "user", "content": messages[-1]["content"] + "\nAn earlier answer failed like this, do it differently:\n" + error[:800]}
                continue
            last_code = code
            messages += [{"role": "assistant", "content": answer},
                         {"role": "user", "content": "It failed:\n" + error + "\nFirst re-read every requirement of the task (a rule may apply to the whole input, not only one part) and find the line that breaks the failing check. Then answer with the corrected code block only."}]
        passed += state == "pass"
        first += state == "pass" and round_ == 1
        print("%-7s %-16s rounds=%d %.0fs" % (name, state, round_, time.time() - start), flush=True)
    print("passed %d/%d (first try %d)" % (passed, len(TASKS), first))
    print("== end")


if __name__ == "__main__":
    main()
