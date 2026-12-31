"""Portable, checksummed workspace history with safe restore semantics."""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import stat
import tempfile
import uuid
import zipfile
from datetime import datetime, timezone
from pathlib import Path, PurePosixPath
from typing import Any


class SnapshotError(ValueError):
    pass


def _session_name(value: str) -> str:
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", value):
        raise SnapshotError("session must be 1-64 safe ASCII characters")
    return value


def _sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def _safe_archive_parts(name: str) -> tuple[str, ...]:
    if not isinstance(name, str) or "\\" in name or ":" in name or name.startswith("/"):
        raise SnapshotError(f"unsafe archive path: {name}")
    rel = PurePosixPath(name)
    if not name or rel.is_absolute() or any(part in ("", ".", "..") for part in rel.parts):
        raise SnapshotError(f"unsafe archive path: {name}")
    return rel.parts


def _files(root: Path):
    root = root.resolve(strict=True)
    if not root.is_dir():
        raise SnapshotError("workspace must be a directory")
    for current, dirs, names in os.walk(root, topdown=True, followlinks=False):
        base = Path(current)
        kept = []
        for name in dirs:
            p = base / name
            if p.name in {".git", ".open-sandbox"}:
                continue
            if p.is_symlink():
                raise SnapshotError(f"symlink is not allowed in snapshot input: {p}")
            kept.append(name)
        dirs[:] = kept
        for name in names:
            p = base / name
            if p.is_symlink() or not p.is_file():
                raise SnapshotError(f"non-regular file is not allowed: {p}")
            yield p, p.relative_to(root).as_posix()


def create_snapshot(workspace: str | Path, store: str | Path, session: str, label: str = "") -> dict[str, Any]:
    session = _session_name(session)
    root = Path(workspace).resolve(strict=True)
    store_root = Path(store).expanduser().resolve()
    session_store = store_root / session
    session_store.mkdir(parents=True, exist_ok=True)
    snapshot_id = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ") + "-" + uuid.uuid4().hex[:8]
    staging = Path(tempfile.mkdtemp(prefix=".snapshot-", dir=session_store))
    try:
        archive = staging / "workspace.zip"
        entries = {}
        total = 0
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
            for path, rel in _files(root):
                info = path.stat()
                digest = _sha256(path)
                entries[rel] = {"sha256": digest, "size": info.st_size, "mode": stat.S_IMODE(info.st_mode)}
                total += info.st_size
                zf.write(path, rel)
        manifest = {
            "schema": "open-sandbox.workspace-snapshot",
            "id": snapshot_id,
            "session": session,
            "createdAtUtc": datetime.now(timezone.utc).isoformat(),
            "label": label[:200],
            "fileCount": len(entries),
            "totalBytes": total,
            "archiveSha256": _sha256(archive),
            "files": entries,
        }
        (staging / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        final = session_store / snapshot_id
        os.replace(staging, final)
        return manifest
    except Exception:
        shutil.rmtree(staging, ignore_errors=True)
        raise


def list_snapshots(store: str | Path, session: str) -> list[dict[str, Any]]:
    session_store = Path(store).expanduser().resolve() / _session_name(session)
    if not session_store.is_dir():
        return []
    result = []
    for path in session_store.iterdir():
        mf = path / "manifest.json"
        if (not path.is_dir() or path.is_symlink() or not mf.is_file()
                or not re.fullmatch(r"\d{8}T\d{6}Z-[0-9a-f]{8}", path.name)):
            continue
        try:
            data = json.loads(mf.read_text(encoding="utf-8"))
            if (isinstance(data, dict)
                    and data.get("schema") == "open-sandbox.workspace-snapshot"
                    and data.get("session") == session and data.get("id") == path.name
                    and isinstance(data.get("createdAtUtc"), str)
                    and isinstance(data.get("label"), str)
                    and isinstance(data.get("fileCount"), int)
                    and isinstance(data.get("totalBytes"), int)):
                result.append({k: data[k] for k in ("id", "createdAtUtc", "label", "fileCount", "totalBytes")})
        except (OSError, json.JSONDecodeError):
            continue
    return sorted(result, key=lambda item: item["id"], reverse=True)


def restore_snapshot(store: str | Path, session: str, snapshot_id: str, destination: str | Path, replace: bool = False) -> dict[str, Any]:
    session = _session_name(session)
    if not re.fullmatch(r"\d{8}T\d{6}Z-[0-9a-f]{8}", snapshot_id):
        raise SnapshotError("invalid snapshot id")
    source = Path(store).expanduser().resolve() / session / snapshot_id
    manifest_path, archive = source / "manifest.json", source / "workspace.zip"
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise SnapshotError("snapshot manifest is missing or invalid") from exc
    if manifest.get("schema") != "open-sandbox.workspace-snapshot" or manifest.get("session") != session or manifest.get("id") != snapshot_id:
        raise SnapshotError("snapshot manifest does not match the requested session/id")
    if _sha256(archive) != manifest.get("archiveSha256"):
        raise SnapshotError("snapshot archive checksum mismatch")
    files = manifest.get("files")
    if not isinstance(files, dict):
        raise SnapshotError("snapshot manifest file list is invalid")
    for name, entry in files.items():
        _safe_archive_parts(name)
        if (not isinstance(entry, dict) or not isinstance(entry.get("sha256"), str)
                or not re.fullmatch(r"[0-9a-f]{64}", entry["sha256"])
                or not isinstance(entry.get("size"), int) or entry["size"] < 0
                or not isinstance(entry.get("mode"), int) or entry["mode"] < 0 or entry["mode"] > 0o777):
            raise SnapshotError(f"invalid manifest entry: {name}")
    dest = Path(destination).expanduser().absolute()
    if dest.exists() and not replace:
        raise SnapshotError(f"destination exists; pass replace=True to preserve it and restore: {dest}")
    if dest.is_symlink():
        raise SnapshotError("destination must not be a symlink")
    dest.parent.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=".open-sandbox-restore-", dir=dest.parent))
    backup = dest.with_name(dest.name + ".before-restore-" + datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ"))
    moved_old = False
    try:
        with zipfile.ZipFile(archive, "r") as zf:
            seen = set()
            for info in zf.infolist():
                parts = _safe_archive_parts(info.filename)
                key = PurePosixPath(*parts).as_posix()
                expected = manifest["files"].get(key)
                mode = (info.external_attr >> 16) & 0xFFFF
                if (expected is None or key.casefold() in seen or info.is_dir()
                        or stat.S_ISLNK(mode) or info.file_size != expected["size"]):
                    raise SnapshotError(f"unexpected archive entry: {key}")
                seen.add(key.casefold())
                data = zf.read(info)
                if hashlib.sha256(data).hexdigest() != expected["sha256"] or len(data) != expected["size"]:
                    raise SnapshotError(f"file checksum mismatch: {key}")
                out = staging.joinpath(*parts)
                out.parent.mkdir(parents=True, exist_ok=True)
                out.write_bytes(data)
                os.chmod(out, int(expected["mode"]))
            if seen != {name.casefold() for name in manifest["files"]}:
                raise SnapshotError("archive is missing files listed in the manifest")
        if dest.exists():
            os.replace(dest, backup)
            moved_old = True
        os.replace(staging, dest)
        return {"restoredSnapshot": snapshot_id, "destination": str(dest), "preservedPreviousWorkspace": str(backup) if moved_old else None}
    except Exception:
        shutil.rmtree(staging, ignore_errors=True)
        if moved_old and not dest.exists() and backup.exists():
            os.replace(backup, dest)
        raise
