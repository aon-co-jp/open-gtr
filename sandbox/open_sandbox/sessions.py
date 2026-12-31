"""Local catalog for independently isolated plugin sessions."""
from __future__ import annotations

import json
import os
import platform
import re
import uuid
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from .plugins import PluginError, _load_manifest, run_plugin


class SessionError(ValueError):
    pass


def _session_id(value: str) -> str:
    if not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{32}", value):
        raise SessionError("invalid session id")
    return value


def _catalog(store: str | Path) -> Path:
    root = Path(store).expanduser().absolute()
    root.mkdir(parents=True, exist_ok=True)
    return root


def _path(store: str | Path, session_id: str) -> Path:
    return _catalog(store) / f"{_session_id(session_id)}.json"


def _read(store: str | Path, session_id: str) -> dict[str, Any]:
    path = _path(store, session_id)
    try:
        record = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise SessionError("session was not found or its record is invalid") from exc
    if (not isinstance(record, dict) or record.get("id") != session_id
            or record.get("schema") != "open-sandbox.plugin-session"):
        raise SessionError("session record does not match its id")
    return record


def _write(store: str | Path, record: dict[str, Any]) -> None:
    path = _path(store, record["id"])
    temporary = path.with_name(f".{record['id']}.{uuid.uuid4().hex}.tmp")
    temporary.write_text(json.dumps(record, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(temporary, path)


def create_session(name: str, workspace: str | Path, store: str | Path,
                   allow_network: bool = False) -> dict[str, Any]:
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", name):
        raise SessionError("session name must be 1-64 safe ASCII characters")
    if not isinstance(allow_network, bool):
        raise SessionError("allow_network must be true or false")
    root = Path(workspace).expanduser().resolve(strict=True)
    if not root.is_dir():
        raise SessionError("workspace must be a directory")
    backend = "windows-appcontainer" if os.name == "nt" else "linux-bubblewrap" if platform.system() == "Linux" else None
    if backend is None:
        raise SessionError("no isolated plugin backend is available on this platform")
    session_id = uuid.uuid4().hex
    record = {"schema": "open-sandbox.plugin-session", "id": session_id, "name": name,
              "workspace": str(root), "backend": backend, "allowNetwork": allow_network,
              "state": "active", "createdAtUtc": datetime.now(timezone.utc).isoformat(), "runCount": 0}
    _write(store, record)
    return record


def list_sessions(store: str | Path) -> list[dict[str, Any]]:
    root = _catalog(store)
    result = []
    for path in root.glob("*.json"):
        if path.is_symlink() or not re.fullmatch(r"[0-9a-f]{32}\.json", path.name):
            continue
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            if (isinstance(data, dict) and data.get("schema") == "open-sandbox.plugin-session"
                    and data.get("id") == path.stem and data.get("state") in {"active", "stopped"}):
                result.append({k: data[k] for k in ("id", "name", "backend", "allowNetwork", "state", "createdAtUtc", "runCount")})
        except (OSError, json.JSONDecodeError, KeyError):
            continue
    return sorted(result, key=lambda item: item["createdAtUtc"], reverse=True)


@contextmanager
def _update_session(store: str | Path, session_id: str):
    """Serialize catalog updates across processes without locking plugin execution."""
    lock = _path(store, session_id).with_suffix(".lock")
    with lock.open("a+b") as handle:
        handle.seek(0)
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(handle.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl
            fcntl.flock(handle, fcntl.LOCK_EX)
        # Closing the handle releases the lock even on failure.
        record = _read(store, session_id)
        yield record
        _write(store, record)


def stop_session(store: str | Path, session_id: str) -> dict[str, Any]:
    with _update_session(store, session_id) as record:
        record["state"] = "stopped"
        record["stoppedAtUtc"] = datetime.now(timezone.utc).isoformat()
    return {"id": session_id, "state": "stopped"}


def run_in_session(store: str | Path, session_id: str, manifest_path: str | Path,
                   output_root: str | Path | None = None, timeout: int = 120) -> dict[str, Any]:
    record = _read(store, session_id)
    if record.get("state") != "active":
        raise SessionError("session is stopped")
    try:
        manifest = _load_manifest(manifest_path)
    except PluginError as exc:
        raise SessionError(str(exc)) from exc
    if manifest.get("network", False) and not record.get("allowNetwork", False):
        raise SessionError("session does not permit network access")
    manifest["name"] = "s" + session_id[:12] + "_" + manifest["name"][:50]
    manifest["network"] = bool(manifest.get("network", False) and record.get("allowNetwork", False))
    run_id = uuid.uuid4().hex
    root = Path(output_root).expanduser().absolute() if output_root else _catalog(store) / "runs"
    output = root / session_id / run_id
    output.mkdir(parents=True, exist_ok=False)
    manifest_file = output / ".plugin.json"
    manifest_file.write_text(json.dumps(manifest, ensure_ascii=False), encoding="utf-8")
    try:
        result = run_plugin(manifest_file, record["workspace"], output / "result", timeout)
    finally:
        manifest_file.unlink(missing_ok=True)
    with _update_session(store, session_id) as current:
        current["runCount"] = int(current.get("runCount", 0)) + 1
        current["lastRunAtUtc"] = datetime.now(timezone.utc).isoformat()
    return {"sessionId": session_id, "runId": run_id, **result}
