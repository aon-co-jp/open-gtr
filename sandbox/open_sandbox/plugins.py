"""Fail-closed plugin execution through bubblewrap on Linux."""
from __future__ import annotations

import json
import os
import platform
import re
import selectors
import shutil
import subprocess
import time
from pathlib import Path
from typing import Any


class PluginError(ValueError):
    pass


def _capture_linux(args: list[str], timeout: float) -> dict[str, Any]:
    """Drain both pipes fairly, retaining only a bounded tail per stream."""
    limit = 16000
    deadline = time.monotonic() + timeout
    tails = {"stdout": bytearray(), "stderr": bytearray()}
    counts = dict.fromkeys(tails, 0)
    with subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as process:
        try:
            with selectors.DefaultSelector() as streams:
                for name in tails:
                    streams.register(getattr(process, name), selectors.EVENT_READ, name)
                while streams.get_map():
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise subprocess.TimeoutExpired(args, timeout)
                    for key, _ in streams.select(remaining):
                        block = os.read(key.fd, 32768)
                        if not block:
                            streams.unregister(key.fileobj)
                            continue
                        counts[key.data] += len(block)
                        tail = tails[key.data]
                        tail.extend(block)
                        del tail[:-limit]
            code = process.wait(timeout=max(0, deadline - time.monotonic()))
        except subprocess.TimeoutExpired as exc:
            process.kill()
            raise PluginError("plugin exceeded its wall-clock timeout") from exc
        finally:
            if process.poll() is None:
                process.kill()
    result: dict[str, Any] = {"exitCode": code}
    for name, tail in tails.items():
        result[name] = tail.decode("utf-8", errors="replace")
        result[name + "Bytes"] = counts[name]
        result[name + "Truncated"] = counts[name] > limit
    return result


def _plugin_name(value: Any) -> str:
    if not isinstance(value, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", value):
        raise PluginError("plugin name must be 1-64 safe ASCII characters")
    return value


def _load_manifest(path: str | Path) -> dict[str, Any]:
    try:
        value = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise PluginError("plugin manifest is missing or invalid") from exc
    if not isinstance(value, dict) or value.get("schema") != "open-sandbox.plugin":
        raise PluginError("unsupported plugin manifest schema")
    command = value.get("command")
    if (not isinstance(command, list) or not command or
            any(not isinstance(arg, str) or "\x00" in arg for arg in command)):
        raise PluginError("plugin command must be a non-empty list of strings")
    if not isinstance(value.get("network", False), bool):
        raise PluginError("plugin network permission must be true or false")
    _plugin_name(value.get("name"))
    return value


def install_plugin(manifest_path: str | Path, store: str | Path, replace: bool = False) -> dict[str, Any]:
    manifest = _load_manifest(manifest_path)
    root = Path(store).expanduser().absolute()
    root.mkdir(parents=True, exist_ok=True)
    destination = root / f"{manifest['name']}.json"
    if destination.is_symlink():
        raise PluginError("plugin registry entry must not be a symlink")
    if destination.exists() and not replace:
        raise PluginError("plugin is already registered; pass replace=True to update it")
    temporary = root / f".{manifest['name']}.json.tmp"
    temporary.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(temporary, destination)
    return {"name": manifest["name"], "registered": True, "manifest": str(destination)}


def list_plugins(store: str | Path) -> list[dict[str, Any]]:
    root = Path(store).expanduser().absolute()
    if not root.is_dir():
        return []
    result = []
    for path in root.glob("*.json"):
        if path.is_symlink():
            continue
        try:
            manifest = _load_manifest(path)
            if path.name == f"{manifest['name']}.json":
                result.append({"name": manifest["name"], "network": manifest.get("network", False),
                               "command": manifest["command"]})
        except PluginError:
            continue
    return sorted(result, key=lambda item: item["name"].casefold())


def run_plugin(manifest_path: str | Path, workspace: str | Path,
               output: str | Path, timeout: int = 120, *, port=None) -> dict[str, Any]:
    """Run a plugin with a read-only workspace and a dedicated writable output."""
    manifest = _load_manifest(manifest_path)
    if os.name == "nt":
        from .windows_appcontainer import WindowsSandboxError, run_windows_plugin
        try:
            return run_windows_plugin(manifest, Path(workspace), Path(output), timeout)
        except WindowsSandboxError as exc:
            raise PluginError(str(exc)) from exc
    from .admission import BusyError, local_job
    try:
        with local_job(output, port) as admission:
            return {**_run_linux(manifest, workspace, output, timeout), "admission": admission}
    except BusyError as exc:
        raise PluginError(str(exc)) from exc


def _run_linux(manifest, workspace, output, timeout):
    if os.name != "posix" or platform.system() != "Linux":
        raise PluginError("isolated plugin execution is currently supported on Linux only")
    bwrap, prlimit = shutil.which("bwrap"), shutil.which("prlimit")
    if not bwrap or not prlimit:
        raise PluginError("plugin execution requires bubblewrap and prlimit")
    if not isinstance(timeout, int) or timeout < 1 or timeout > 3600:
        raise PluginError("plugin timeout must be between 1 and 3600 seconds")
    root = Path(workspace).resolve(strict=True)
    if not root.is_dir():
        raise PluginError("workspace must be a directory")
    out = Path(output).expanduser().absolute()
    if out == root or root in out.parents or out in root.parents:
        raise PluginError("plugin output must be separate from the workspace")
    if out.exists() and (out.is_symlink() or not out.is_dir()):
        raise PluginError("plugin output must be a directory and must not be a symlink")
    out.mkdir(parents=True, exist_ok=True)
    command = list(manifest["command"])
    if command[0].startswith("/workspace/"):
        relative = Path(command[0]).relative_to("/workspace")
        app = (root / relative).resolve(strict=True)
        if not app.is_relative_to(root) or not app.is_file():
            raise PluginError("expected a workspace executable")
        command[0] = str(Path("/workspace") / app.relative_to(root))
    else:
        executable = shutil.which(command[0])
        if not executable:
            raise PluginError("plugin executable was not found on the host")
        resolved_executable = Path(executable).resolve()
        if not any(resolved_executable.is_relative_to(Path(base)) for base in ("/usr", "/bin", "/lib", "/lib64")):
            raise PluginError("plugin executable must be under a read-only system directory")
        command[0] = str(resolved_executable)
    args = [bwrap, "--die-with-parent", "--new-session", "--unshare-all"]
    if manifest.get("network", False):
        args.remove("--unshare-all")
        args.extend(["--unshare-user", "--unshare-pid", "--unshare-ipc", "--unshare-uts", "--unshare-cgroup"])
    for system_path in ("/usr", "/bin", "/lib", "/lib64"):
        if Path(system_path).exists():
            args.extend(["--ro-bind", system_path, system_path])
    args.extend(["--dir", "/etc", "--ro-bind-try", "/etc/ssl", "/etc/ssl",
                 "--ro-bind-try", "/etc/hosts", "/etc/hosts",
                 "--ro-bind-try", "/etc/resolv.conf", "/etc/resolv.conf",
                 "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
                 "--ro-bind", str(root), "/workspace", "--bind", str(out), "/output",
                 "--chdir", "/workspace", "--clearenv", "--setenv", "PATH", "/usr/bin:/bin",
                 "--setenv", "HOME", "/tmp", "--"])
    # Apply the process limit after namespace creation so host tasks do not
    # prevent bubblewrap from starting the isolated process on WSL2.
    args.extend([prlimit, "--nproc=32", "--", *command])
    result = _capture_linux([prlimit, "--cpu=60", "--as=1073741824",
                             "--fsize=67108864", "--", *args], timeout)
    return {"plugin": manifest["name"],
            **result, "networkEnabled": manifest.get("network", False),
            "output": str(out)}


def registered_manifest(name: str, store: str | Path) -> Path:
    name = _plugin_name(name)
    path = Path(store).expanduser().absolute() / f"{name}.json"
    if path.is_symlink() or not path.is_file():
        raise PluginError(f"plugin is not registered: {name}")
    manifest = _load_manifest(path)
    if manifest["name"] != name:
        raise PluginError("registered plugin name does not match its file")
    return path
