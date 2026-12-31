"""Threaded preflight and asynchronous supervision of independent local jobs."""
from __future__ import annotations

import asyncio
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import re
import sys
import time

from .auto_target import kind
from .plugins import _load_manifest


def validate(jobs, workers):
    if type(workers) is not int or not 1 <= workers <= 4:
        raise ValueError("workers must be 1..4")
    if not isinstance(jobs, list) or not 1 <= len(jobs) <= 256:
        raise ValueError("provide a JSON array of 1..256 jobs")
    names = set()
    for job in jobs:
        if not isinstance(job, dict) or not isinstance(job.get("id"), str):
            raise ValueError("each job needs an id")
        name = job["id"].casefold()
        if not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,63}", name) or name in names:
            raise ValueError("expected distinct ASCII job ids")
        names.add(name)
        keys = set(job) - {"id", "timeout"}
        if keys != {"manifest", "workspace"} and not ({"target"} <= keys <= {"target", "port", "arg", "distro"}):
            raise ValueError(f"{name}: use target or manifest and workspace")
        if type(job.get("timeout", 120)) is not int or not 1 <= job.get("timeout", 120) <= 3600:
            raise ValueError(f"{name}: invalid timeout")
        if type(job.get("port", 8080)) is not int or not 1024 <= job.get("port", 8080) <= 65535:
            raise ValueError(f"{name}: invalid port")
        if not isinstance(job.get("arg", []), list) or not all(isinstance(s, str) for s in job.get("arg", [])):
            raise ValueError(f"{name}: arg must be a string array")
        for key in keys - {"port", "arg"}:
            if not isinstance(job[key], str) or not job[key].strip():
                raise ValueError(f"{name}: invalid {key}")


def prepare(job, base, output):
    destination = output / job["id"]
    if destination.exists() or destination.is_symlink():
        raise ValueError("output already exists; use a fresh output root")
    args = ["--timeout", str(job.get("timeout", 120)), "--output", str(destination)]
    if "manifest" in job:
        manifest = (base / job["manifest"]).resolve(strict=True)
        workspace = (base / job["workspace"]).resolve(strict=True)
        _load_manifest(manifest)
        if not workspace.is_dir():
            raise ValueError("workspace must be a directory")
        return ["plugin-run", "--manifest", str(manifest), "--workspace", str(workspace), *args]
    target = job["target"]
    if not target.startswith(("https://", "http://")):
        target = str((base / target).resolve(strict=True))
    if kind(target) not in ("linux", "windows", "web", "url"):
        raise ValueError("batch supports local applications and web checks only")
    for key in ("port", "distro"):
        if key in job:
            args.extend(["--" + key, str(job[key])])
    args.extend("--arg=" + value for value in job.get("arg", []))
    return ["auto", target, "--run", *args]


async def _tail(stream):
    data = bytearray()
    while block := await stream.read(32768):
        data.extend(block)
        del data[:-262144]
    return data.decode("utf8", "replace")


async def launch(args):
    code = ("import sys; sys.path.insert(0,sys.argv.pop(1)); "
            "from open_sandbox.diagnostics import main; sys.exit(main())")
    process = await asyncio.create_subprocess_exec(
        sys.executable, "-IB", "-X", "utf8", "-c", code, str(Path(__file__).resolve().parents[1]), *args,
        stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE)
    streams = asyncio.gather(_tail(process.stdout), _tail(process.stderr))
    try:
        stdout, stderr = await asyncio.shield(streams)
        code = await process.wait()
    finally:
        if process.returncode is None:
            try:
                process.kill()
            except ProcessLookupError:
                pass
            await streams
            await process.wait()
    result = {}
    try:
        result = json.loads(stdout if args[0] == "plugin-run" else stdout.strip().splitlines()[-1])
    except (ValueError, IndexError):
        pass
    if not isinstance(result, dict):
        result = {}
    if code == 0 and "exitCode" not in result:
        return {"status": "failed", "error": "missing application result"}
    if not code:
        code = result["exitCode"]
    return {"status": "deferred" if code == 75 and "exitCode" not in result else "failed" if code else "passed",
            "exitCode": code, "result": result, "error": stderr.strip()}


async def run_batch(jobs, *, base=Path.cwd(), output=Path("batch-output"), workers=4, execute=False):
    """Yield one event per job in completion order. Paths are relative to base."""
    validate(jobs, workers)
    base = Path(base).resolve()
    output = (base / output).resolve()
    loop = asyncio.get_running_loop()
    slots = asyncio.Semaphore(workers)
    with ThreadPoolExecutor(max_workers=workers, thread_name_prefix="sandbox-check") as pool:
        async def one(job):
            async with slots:
                start = time.monotonic()
                try:
                    args = await loop.run_in_executor(pool, prepare, job, base, output)
                    result = await launch(args) if execute else {"status": "planned", "runner": args[0]}
                except (OSError, ValueError, RuntimeError) as exc:
                    result = {"status": "failed", "error": str(exc)}
                return {"id": job["id"], "seconds": round(time.monotonic()-start, 3), **result}

        tasks = [asyncio.create_task(one(job)) for job in jobs]
        try:
            for done in asyncio.as_completed(tasks):
                yield await done
        finally:
            for task in tasks:
                task.cancel()
            await asyncio.gather(*tasks, return_exceptions=True)


async def cli(args):
    source = args.file.resolve(strict=True)
    jobs = json.loads(source.read_text(encoding="utf-8-sig"))
    counts = {}
    async for item in run_batch(jobs, base=source.parent, output=args.output, workers=args.workers, execute=args.run):
        print(json.dumps(item), flush=True)
        key = item["status"]
        counts[key] = counts.get(key, 0) + 1
    print(json.dumps({"summary": counts}), flush=True)
    return 1 if counts.get("failed") else 75 if counts.get("deferred") else 0
