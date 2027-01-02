#!/usr/bin/env python3
"""Multi-language version of coder.py: ask a local model, build, test, feed the error back.

  python3 -I polycoder.py --url http://127.0.0.1:4601 [--lang rust,c,...] [--rounds 6]
  python3 -I polycoder.py --selftest     (no model: checks every language with a correct answer)

Languages whose compiler is missing are skipped. Programs run only inside coder.isolated().
"""
import argparse, os, re, shutil, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder

# fee(cost, percent): add the percentage, rounding up to a whole cent
SPEC = "fee(cost, percent) takes two non-negative integers and returns cost plus percent percent, rounded up to an integer."
CASES = [((1000, 15), 1150), ((1, 15), 2), ((999, 0), 999)]


def asserts(line):
    return "".join(line.format(a=a, b=b, w=w) for (a, b), w in CASES)


# name: (label, source file, harness(code), build command or None, run command, reference answer)
LANGS = {
    "rust": ("Rust function `pub fn fee(cost: u64, percent: u64) -> u64`", "t.rs",
             lambda c: c + "\nfn main(){" + asserts("assert_eq!(fee({a},{b}),{w});") + "}\n",
             ["rustc", "--edition", "2021", "t.rs", "-o", "t"], ["./t"],
             "pub fn fee(cost: u64, percent: u64) -> u64 { (cost * (100 + percent) + 99) / 100 }"),
    "c": ("C function `long fee(long cost, long percent)`", "t.c",
          lambda c: c + "\n#include <stdlib.h>\nint main(void){" + asserts("if(fee({a},{b})!={w})abort();") + "return 0;}\n",
          ["gcc", "-std=c17", "-Wall", "-Werror=implicit-function-declaration", "t.c", "-o", "t"], ["./t"],
          "long fee(long cost, long percent) { return (cost * (100 + percent) + 99) / 100; }"),
    "cpp": ("C++ function `long fee(long cost, long percent)`", "t.cpp",
            lambda c: c + "\n#include <cstdlib>\nint main(){" + asserts("if(fee({a},{b})!={w})std::abort();") + "}\n",
            ["g++", "-std=c++20", "t.cpp", "-o", "t"], ["./t"],
            "long fee(long cost, long percent) { return (cost * (100 + percent) + 99) / 100; }"),
    "python": ("Python function `def fee(cost, percent)`", "t.py",
               lambda c: c + "\n" + asserts("assert fee({a},{b}) == {w}\n"),
               None, ["python3", "-I", "t.py"],
               "def fee(cost, percent):\n    return (cost * (100 + percent) + 99) // 100"),
    "php": ("PHP function `function fee(int $cost, int $percent): int` (start with <?php)", "t.php",
            lambda c: c + "\n" + asserts("if (fee({a},{b}) !== {w}) exit(1);\n"),
            ["php", "-l", "t.php"], ["php", "t.php"],
            "<?php\nfunction fee(int $cost, int $percent): int { return intdiv($cost * (100 + $percent) + 99, 100); }"),
    "ruby": ("Ruby method `def fee(cost, percent)`", "t.rb",
             lambda c: c + "\n" + asserts("raise 'fail' unless fee({a},{b}) == {w}\n"),
             ["ruby", "-c", "t.rb"], ["ruby", "t.rb"],
             "def fee(cost, percent)\n  (cost * (100 + percent) + 99) / 100\nend"),
    "perl": ("Perl subroutine `sub fee` with arguments ($cost, $percent)", "t.pl",
             lambda c: "use strict; use warnings;\n" + c + "\n" + asserts("die 'fail' unless fee({a},{b}) == {w};\n"),
             ["perl", "-c", "t.pl"], ["perl", "t.pl"],
             "sub fee { my ($c, $p) = @_; return int(($c * (100 + $p) + 99) / 100); }"),
}


def check(lang, code):
    _, name, harness, build, run, _ = LANGS[lang]
    work = tempfile.mkdtemp(prefix="poly-")
    try:
        with open(os.path.join(work, name), "w") as f:
            f.write(harness(code))
        if build:
            built = subprocess.run(build, cwd=work, capture_output=True, text=True, timeout=120)
            if built.returncode:
                return "build error", (built.stdout + built.stderr)[:4000]
        ran = subprocess.run(coder.isolated(["sh", "-c", 'cd "$0" && exec "$@"', work] + run),
                             capture_output=True, text=True, timeout=20)
        return ("pass", "") if ran.returncode == 0 else ("test failed", (ran.stdout + ran.stderr)[-1500:])
    except subprocess.TimeoutExpired:
        return "timeout", "the program did not finish in time"
    finally:
        shutil.rmtree(work, ignore_errors=True)


def solve(url, lang, rounds):
    messages = [{"role": "system", "content": "Answer with exactly one fenced code block containing only the requested function. No main, no tests."},
                {"role": "user", "content": "Write a " + LANGS[lang][0] + ". " + SPEC}]
    state, last, temperature = "no answer", None, 0.0
    for n in range(1, rounds + 1):
        answer = coder.ask(url, messages, temperature)
        blocks = re.findall(r"```[\w+#-]*\n(.*?)```", answer, re.S)
        code = blocks[-1] if blocks else answer
        state, error = check(lang, code)
        if state == "pass":
            break
        temperature, last = (min(temperature + 0.3, 0.9) if code == last else temperature), code
        messages = messages[:2] + [{"role": "assistant", "content": answer},
                                   {"role": "user", "content": "It failed:\n" + error + "\nAnswer with the corrected code block only."}]
    return state, n


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--url", default="http://127.0.0.1:4601")
    p.add_argument("--lang", default=",".join(LANGS))
    p.add_argument("--rounds", type=int, default=6)
    p.add_argument("--selftest", action="store_true")
    a = p.parse_args()
    if subprocess.run(coder.isolated(["true"]), capture_output=True).returncode:
        sys.exit("isolation is not available: nothing is run")
    passed = total = 0
    for lang in a.lang.split(","):
        tool = (LANGS[lang][3] or LANGS[lang][4])[0]
        if not shutil.which(tool):
            print("%-7s skipped (%s not installed)" % (lang, tool), flush=True)
            continue
        start = time.time()
        try:
            state, n = (check(lang, LANGS[lang][5])[0], 0) if a.selftest else solve(a.url, lang, a.rounds)
        except Exception as e:
            state, n = "request failed: %s" % e, 0
        total += 1
        passed += state == "pass"
        print("%-7s %-12s rounds=%d %.0fs" % (lang, state, n, time.time() - start), flush=True)
    print("passed %d/%d" % (passed, total))
    sys.exit(0 if passed == total else 1)


if __name__ == "__main__":
    main()
