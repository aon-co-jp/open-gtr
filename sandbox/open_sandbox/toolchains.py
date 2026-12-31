"""Detect common project runtimes. Only fixed public project names leave this host."""
import concurrent.futures
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import urlencode
import webbrowser

from .setup_guide import probe

# Repository, upstream tag prefix and official documentation site.
SOURCES = {
    "Python": ("python/cpython", "v", "python.org"),
    "Rust": ("rust-lang/rust", "", "rust-lang.org"),
    "Node.js": ("nodejs/node", "v", "nodejs.org"),
    "FastAPI": ("fastapi/fastapi", "", "fastapi.tiangolo.com"),
    "Django": ("django/django", "", "djangoproject.com"),
    "React": ("facebook/react", "v", "react.dev"),
    "Next.js": ("vercel/next.js", "v", "nextjs.org"),
    "Nuxt": ("nuxt/nuxt", "v", "nuxt.com"),
    "NestJS": ("nestjs/nest", "v", "nestjs.com"),
    "Axum": ("tokio-rs/axum", "axum-v", "docs.rs/axum"),
    "Actix Web": ("actix/actix-web", "web-v", "actix.rs"),
}


def latest(name):
    repo, prefix, _ = SOURCES[name]
    try:
        result = subprocess.run(["git", "ls-remote", "--tags", "--refs",
                                 f"https://github.com/{repo}.git", f"refs/tags/{prefix}[0-9]*"],
                                capture_output=True, text=True, timeout=20,
                                env={**os.environ, "GIT_TERMINAL_PROMPT": "0"})
    except (OSError, subprocess.TimeoutExpired):
        return None
    if result.returncode:
        return None
    versions = re.findall(r"refs/tags/" + re.escape(prefix) + r"([0-9]+[.][0-9]+[.][0-9]+)$",
                          result.stdout, re.MULTILINE)
    return max(versions, key=lambda v: tuple(map(int, v.split("."))), default=None)


def toolchain(names, extra):
    paths = [*os.get_exec_path(), *extra]
    for directory in paths:
        if not directory or not Path(directory).is_absolute():
            continue
        tools = [Path(directory) / (n + (".exe" if os.name == "nt" else "")) for n in names]
        if not all(t.is_file() for t in tools):
            continue
        versions = [probe(str(t), "--version") for t in tools]
        if all(v and re.search(r"[0-9]+[.][0-9]+", v) for v in versions):
            return dict(zip(map(str, tools), versions))
    return {}


def inspect_project(root, online=False, google=False):
    root = root.resolve(strict=True)
    if not root.is_dir():
        raise ValueError("select a project directory")
    selected = {"Python": {"runtime": sys.version.split()[0], "path": sys.executable}}
    cargo = root / "Cargo.toml"
    if cargo.is_file():
        home = Path(os.getenv("RUSTUP_HOME", Path.home() / ".rustup"))
        dirs = [Path(os.getenv("CARGO_HOME", Path.home() / ".cargo")) / "bin"]
        dirs.extend(sorted((home / "toolchains").glob("stable-*/bin")))
        pair = toolchain(["rustc", "cargo"], dirs)
        selected["Rust"] = pair or {"install": "https://rustup.rs/"}
        text = cargo.read_text(encoding="utf-8-sig")
        for key, name in [("axum", "Axum"), ("actix-web", "Actix Web")]:
            if re.search(r"(?m)^\s*" + key + r"\s*=", text):
                selected[name] = {"check": "cargo tree --locked --offline -p " + key}
    package = root / "package.json"
    if package.is_file():
        data = json.loads(package.read_text(encoding="utf-8-sig"))
        deps = {**data.get("devDependencies", {}), **data.get("dependencies", {})}
        selected["Node.js"] = toolchain(["node"], [Path.home() / ".local/bin"]) or {"install": "https://nodejs.org/"}
        for key, name in [("react", "React"), ("next", "Next.js"), ("nuxt", "Nuxt"), ("@nestjs/core", "NestJS")]:
            if key in deps:
                meta = root / "node_modules" / key / "package.json"
                selected[name] = {"requested": deps[key], "installed": json.loads(meta.read_text(encoding="utf8")).get("version") if meta.is_file() else None}
    for file in ["requirements.txt", "pyproject.toml"]:
        path = root / file
        if path.is_file():
            from importlib.metadata import PackageNotFoundError, version
            for name in ("FastAPI", "Django"):
                if re.search(r"(?i)\b" + name + r"\b", path.read_text(encoding="utf-8-sig")):
                    try:
                        selected[name] = {"installed": version(name)}
                    except PackageNotFoundError:
                        selected[name] = {"installed": None, "help": "Check your virtual environment and lockfile."}
    if online:
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            for name, tag in zip(selected, pool.map(latest, selected)):
                selected[name]["highestStableTag"] = tag
                selected[name]["source"] = "https://github.com/" + SOURCES[name][0] + "/tags"
    for name, record in selected.items():
        query = f"site:{SOURCES[name][2]} {name} latest stable release"
        record["google"] = "https://www.google.com/search?" + urlencode({"q": query})
        if google:
            record["opened"] = webbrowser.open_new_tab(record["google"])
    return selected
