"""Choose a runtime without silently falling back to direct host execution."""
import json
import os
from pathlib import Path
import platform
import re
import shlex
import shutil
import subprocess
import tempfile
from urllib.parse import urlsplit

from .plugins import run_plugin
from .diagnostics import android_form_factor
from .setup_guide import probe, sdk_tool


def options(parser):
    parser.add_argument("target", help="EXE, ELF, HTML, HTTP(S) URL, APK or android:package")
    parser.add_argument("--run", action="store_true")
    parser.add_argument("--output", type=Path, default=Path("sandbox-result"))
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument("--serial")
    parser.add_argument("--install", action="store_true", help="allow APK installation on the selected device")
    parser.add_argument("--vps", help="explicit SSH opt-in; use prototype:elf or prototype:web for smoke tests")
    parser.add_argument("--vps-prefix", help="absolute remote installation directory for the VPS archive")
    parser.add_argument("--distro", help="WSL2 distribution (prefers Ubuntu-F when installed)")
    parser.add_argument("--port", type=int, default=8080)
    parser.add_argument("--arg", action="append", default=[], help="repeat for local Windows or Linux app arguments")


def kind(target):
    if target.startswith("android:"):
        return "android"
    if target.startswith(("https://", "http://")):
        if not urlsplit(target).hostname:
            raise ValueError("missing website host")
        return "url"
    path = Path(target)
    if path.is_dir():
        path = path / "index.html"
    if not path.is_file():
        raise ValueError("target not found")
    if path.suffix.lower() in (".html", ".htm"):
        return "web"
    if path.suffix.lower() == ".apk":
        return "apk"
    with path.open("rb") as stream:
        magic = stream.read(4)
    if magic == b"\x7fELF":
        return "linux"
    if magic[:2] == b"MZ" and path.suffix.lower() == ".exe":
        return "windows"
    raise ValueError("unsupported application format")


def android(a, mode):
    adb = sdk_tool("adb")
    rows = (probe(adb, "devices") or "").splitlines() if adb else []
    ready = sorted({row[0] for row in map(str.split, rows)
                    if len(row) >= 2 and row[1] == "device"})
    phones = [s for s in ready if not s.startswith("emulator-")]
    candidates = phones or ready
    serial = a.serial or (candidates[0] if len(candidates) == 1 else None)
    if serial not in ready:
        raise ValueError("select one authorized device with --serial or start an AVD: open-sandbox setup")
    shell = (adb, "-s", serial, "shell")
    kind = android_form_factor(probe(*shell, "getprop", "ro.build.characteristics"),
                               probe(*shell, "pm", "list", "features"),
                               probe(*shell, "am", "get-config"))
    if mode == "apk":
        action = ["install", str(Path(a.target).resolve())]
    else:
        package = a.target.partition(":")[2]
        if not re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*(?:[.][A-Za-z][A-Za-z0-9_]*)+", package):
            raise ValueError("invalid Android package")
        category = "LEANBACK_LAUNCHER" if kind == "tv" else "LAUNCHER"
        intent = ["--user", "current", "-a", "android.intent.action.MAIN",
                  "-c", "android.intent.category." + category, "-p", package]
        resolved = probe(adb, "-s", serial, "shell", "cmd", "package", "resolve-activity",
                         "--brief", *intent)
        activity = re.compile(re.escape(package) + r"/[.]?[A-Za-z_][A-Za-z0-9_.]*")
        components = [line.strip() for line in (resolved or "").splitlines()
                      if activity.fullmatch(line.strip())]
        if len(components) != 1:
            raise ValueError("no unique launcher activity for this package and Android user")
        action = ["shell", "am", "start", "-W", *intent[:-2], "-n", components[0]]
    print(json.dumps({"backend": "adb", "serial": serial, "formFactor": kind, "action": action, "isolatedByOpenSandbox": False}), flush=True)
    if not a.run:
        return 0
    if mode == "apk" and not a.install:
        raise ValueError("APK installation requires --install")
    result = subprocess.run([adb, "-s", serial, *action], timeout=a.timeout,
                            capture_output=True, encoding="utf-8", errors="replace")
    print(result.stdout + result.stderr, flush=True)
    if result.returncode:
        return result.returncode
    lines = {line.strip() for line in result.stdout.splitlines()}
    if mode == "apk":
        return 0 if "Success" in lines else 1
    return 0 if "Status: ok" in lines else 1


def wsl_ready(exe, distro, mode):
    tools = ["wslpath", "bwrap", "prlimit"]
    if mode == "url":
        tools.append("curl")
    check = ("import sys,shutil; sys.exit(0 if sys.version_info >= (3,10) "
             "and all(map(shutil.which,sys.argv[1:])) else 1)")
    try:
        result = subprocess.run([exe, "-d", distro, "--exec", "python3", "-IB", "-c", check, *tools],
                                capture_output=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return False
    return result.returncode == 0


def wsl(a, mode):
    exe = shutil.which("wsl.exe")
    listing = probe(exe, "--list", "--verbose") if exe else None
    names = []
    for line in (listing or "").splitlines():
        fields = line.lstrip("\ufeff").strip().lstrip("* ").rsplit(None, 2)
        if len(fields) == 3 and fields[-1] == "2":
            names.append(fields[0])
    if not names or (a.distro and a.distro not in names):
        raise ValueError("WSL2 unavailable: run open-sandbox setup and check wsl --list --verbose")
    candidates = [a.distro] if a.distro else list(dict.fromkeys(names))
    candidates.sort(key=lambda name: name.casefold() != "ubuntu-f")
    # Previews never boot a distro. Retry prerequisite checks only, never the app.
    distro = next((name for name in candidates if not a.run or wsl_ready(exe, name, mode)), None)
    if not distro:
        raise ValueError(f"No ready WSL2 distribution among {candidates}: check Python 3.10+, "
                         "wslpath, bubblewrap, util-linux and curl for URLs")
    print(json.dumps({"backend": "WSL2", "distro": distro, "target": mode,
                      "prerequisitesChecked": a.run}), flush=True)
    if not a.run:
        return 0
    prefix = [exe, "-d", distro, "--exec"]
    def convert(path):
        return subprocess.check_output([*prefix, "wslpath", "-a", str(path.resolve())],
                                       text=True, timeout=60).strip()
    source = convert(Path(__file__).resolve().parents[1])
    target = a.target if mode == "url" else convert(Path(a.target))
    code = "import sys; sys.path.insert(0,sys.argv.pop(1)); from open_sandbox.diagnostics import main; sys.exit(main())"
    return subprocess.run([*prefix, "python3", "-IB", "-c", code, source, "auto", target,
                           *["--arg=" + value for value in a.arg],
                           "--run", "--timeout", str(a.timeout), "--port", str(a.port),
                           "--output", convert(a.output)]).returncode


def run_exe(path, arguments, output, timeout):
    if os.name != "nt":
        raise ValueError("Windows AppContainer required")
    from .windows_appcontainer import run_windows_plugin
    app = path.resolve(strict=True)
    if not app.is_file() or app.suffix.lower() != ".exe" or app.parent == app.parent.parent:
        raise ValueError("select an EXE inside a dedicated app directory")
    if output.exists() or output.is_symlink():
        raise ValueError("select a new output directory outside the app directory")
    manifest = {"name": str(app), "network": False, "command": [app.name, *arguments]}
    return run_windows_plugin(manifest, app.parent, output.resolve(), timeout)


def dispatch(a, *, ephemeral=False):
    if a.vps_prefix is not None and not a.vps:
        raise ValueError("--vps-prefix requires an explicit --vps host")
    if any(value is not None and not value.strip() for value in (a.vps, a.distro, a.serial)):
        raise ValueError("empty host, distro or device selector")
    if not 1 <= a.timeout <= 3600 or not 1024 <= a.port <= 65535:
        raise ValueError("timeout must be 1..3600 and port 1024..65535")
    if a.vps:
        if a.arg or a.serial or a.install:
            raise ValueError("remote mode does not support device options or app arguments")
        if a.distro or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", a.vps):
            raise ValueError("use one SSH host alias or --distro")
        from .vps import PROTOTYPES
        if a.target in PROTOTYPES:
            a.timeout = min(5, a.timeout)
        elif not a.target.startswith(("/", "http://", "https://")):
            raise ValueError("use an absolute remote Linux path or an HTTP(S) URL")
        launcher = "open-sandbox"
        if a.vps_prefix is not None:
            prefix = a.vps_prefix.rstrip("/")
            if not re.fullmatch(r"(?:/[A-Za-z0-9_][A-Za-z0-9_.-]*)+", prefix):
                raise ValueError("use an absolute remote installation directory")
            launcher = prefix + "/bin/open-sandbox"
        remote = [launcher, "vps", a.target, "--timeout", str(min(a.timeout, 55)), "--port", str(a.port)]
        if str(a.output) != "sandbox-result":
            raise ValueError("VPS output is temporary; persistent --output is unsupported")
        if a.run:
            remote.append("--run")
        print(json.dumps({"backend": "SSH", "host": a.vps, "remote": remote}), flush=True)
        if not a.run:
            return 0
        site = a.target == "prototype:web" or (
            a.target.startswith("/") and a.target.lower().endswith((".html", ".htm", "/")))
        forward = ["-L", f"127.0.0.1:{a.port}:127.0.0.1:{a.port}", "-o", "ExitOnForwardFailure=yes"] if site else []
        return subprocess.run(["ssh", "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10",
                               *forward, a.vps, shlex.join(remote)], timeout=95).returncode
    mode = kind(a.target)
    if a.distro and (os.name != "nt" or mode not in ("linux", "web", "url")):
        raise ValueError("--distro requires a WSL2 target on Windows")
    if a.port != 8080 and mode != "web":
        raise ValueError("--port applies only to static sites")
    if a.arg and mode not in ("linux", "windows"):
        raise ValueError("--arg requires a local executable")
    if (a.serial and mode not in ("android", "apk")) or (a.install and mode != "apk"):
        raise ValueError("device options do not match the selected target")
    if mode in ("apk", "android"):
        return android(a, mode)
    if mode == "windows":
        if os.name != "nt":
            raise ValueError("Windows AppContainer required")
        print('{"backend":"Windows AppContainer","experimental":true}', flush=True)
        if not a.run:
            return 0
        result = run_exe(Path(a.target), a.arg, a.output, a.timeout)
    elif os.name == "nt":
        return wsl(a, mode)
    elif platform.system() != "Linux":
        raise ValueError("requires Linux, WSL2 or --vps HOST")
    else:
        if not shutil.which("bwrap") or not shutil.which("prlimit"):
            raise ValueError("missing bubblewrap or prlimit: open-sandbox setup")
        print(json.dumps({"backend": "linux-bubblewrap", "target": mode, "network": mode != "linux"}), flush=True)
        if not a.run:
            return 0
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(a.target).resolve() if mode != "url" else Path(tmp) / "empty"
            if mode == "url":
                app.mkdir()
                command = ["curl", "--fail", "--silent", "--show-error", "--globoff", "--max-time",
                           str(a.timeout), "--output", "/output/index.html", "--", a.target]
            elif mode == "web":
                if app.is_dir():
                    app = app / "index.html"
                if any(p.is_symlink() for p in app.parent.rglob("*")):
                    raise ValueError("use a dedicated static directory without symlinks")
                print(f"Preview http://127.0.0.1:{a.port}/{app.name} for up to {a.timeout}s", flush=True)
                command = ["python3", "-I", "-c",
                           "import http.server as h, threading, sys; s=h.ThreadingHTTPServer(('127.0.0.1',int(sys.argv[1])),h.SimpleHTTPRequestHandler); threading.Timer(int(sys.argv[2]),s.shutdown).start(); s.serve_forever()",
                           str(a.port), str(a.timeout)]
            else:
                command = ["/workspace/" + app.name, *a.arg]
            workspace = app if mode == "url" else app.parent
            if workspace == workspace.parent:
                raise ValueError("select a dedicated workspace")
            manifest = Path(tmp) / "app.json"
            manifest.write_text(json.dumps({"schema": "open-sandbox.plugin", "name": "auto",
                                            "command": command, "network": mode != "linux"}))
            timeout = min(3600, a.timeout + 3) if mode == "web" else a.timeout
            if ephemeral:
                # Admission already happened in the controller, before the cgroup cap.
                from .plugins import _load_manifest, _run_linux
                result = _run_linux(_load_manifest(manifest), workspace, a.output.resolve(), timeout)
            else:
                result = run_plugin(manifest, workspace, a.output.resolve(), timeout,
                                    port=a.port if mode == "web" else None)
    if ephemeral:
        result.pop("output", None)
        result["outputRetention"] = "discarded-on-exit"
    print(json.dumps(result))
    return 0 if result["exitCode"] == 0 else 1
