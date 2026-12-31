"""One transient Linux job, no resident controller or persistent output."""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from .capacity import MIB, assess
from .admission import reserve

UNIT = "open-sandbox-vps.service"
WORK = Path("/run/open-sandbox-work")
LIMITS = ("DynamicUser=yes", "MemoryAccounting=yes", "MemoryMax=128M",
          "MemorySwapMax=0", "TasksMax=16", "CPUQuota=50%", "RuntimeMaxSec=60",
          "TimeoutStopSec=3", "KillMode=control-group", "ProtectSystem=strict",
          "ProtectHome=yes", f"TemporaryFileSystem={WORK}:mode=1777,size=256M,nosuid,nodev")
TOOLS = ("systemd-run", "bwrap", "prlimit", "python3")
PROTOTYPES = ("prototype:elf", "prototype:web")


def prototype(target, directory):
    """Use a fixed fixture in the job's private filesystem; never copy a project."""
    directory.mkdir(mode=0o700)
    if target == "prototype:elf":
        executable = directory / "check"
        shutil.copyfile("/usr/bin/true", executable)
        executable.chmod(0o700)
        return str(executable)
    if target == "prototype:web":
        page = directory / "index.html"
        page.write_text("open-sandbox prototype\n", encoding="ascii")
        return str(page)
    raise ValueError("unknown prototype")


def worker(target, timeout, port):
    """Check the kernel's effective controls before opening a workload."""
    if os.geteuid() == 0:
        raise RuntimeError("VPS worker must be unprivileged")
    line = next((s for s in Path("/proc/self/cgroup").read_text().splitlines()
                 if s.startswith("0::/")), None)
    if not line:
        raise RuntimeError("unified cgroup v2 required")
    group = Path("/sys/fs/cgroup") / line[4:]
    for key, limit in (("memory.max", 128*MIB), ("memory.swap.max", 0), ("pids.max", 16)):
        value = (group / key).read_text().strip()
        if value == "max" or int(value) > limit:
            raise RuntimeError(f"missing limit: {key}")
    quota, period = (group / "cpu.max").read_text().split()
    if quota == "max" or int(quota)*2 > int(period):
        raise RuntimeError("missing CPU limit")
    disk = os.statvfs(WORK)
    if not WORK.is_mount() or disk.f_blocks*disk.f_frsize > 256*MIB:
        raise RuntimeError("missing bounded temporary filesystem")
    from .auto_target import kind, dispatch, options
    import argparse
    if target in PROTOTYPES:
        target = prototype(target, WORK / "prototype")
    if kind(target) not in ("linux", "web", "url"):
        raise ValueError("VPS accepts Linux ELF, static sites and HTTP(S) checks only")
    parser = argparse.ArgumentParser()
    options(parser)
    return dispatch(parser.parse_args([target, "--run", "--output", str(WORK / "result"),
                                       "--timeout", timeout, "--port", port]), ephemeral=True)


def service_command(target, timeout, port, unit=UNIT):
    package_root = str(Path(__file__).resolve().parents[1])
    code = ("import sys; sys.path.insert(0, sys.argv[1]); "
            "from open_sandbox.vps import worker; sys.exit(worker(*sys.argv[2:]))")
    return ["systemd-run", "--unit=" + unit, "--wait", "--pipe", "--collect", "--quiet",
            "--expand-environment=no", "--setenv=PATH=/usr/local/bin:/usr/bin:/bin",
            f"--setenv=TMPDIR={WORK}",
            *["--property=" + item for item in LIMITS], "--",
            "/usr/bin/python3", "-IB", "-c", code, package_root, target,
            str(min(timeout, 55)), str(port)]


def handle(args):
    if sys.platform != "linux":
        raise ValueError("run vps on a Linux systemd host")
    if not (1 <= args.timeout <= 3600 and 1024 <= args.port <= 65535):
        raise ValueError("invalid port or timeout")
    target = args.target
    if target in PROTOTYPES:
        args.timeout = min(args.timeout, 5)
        if target == "prototype:elf" and args.port != 8080:
            raise ValueError("--port applies only to static sites")
    elif target and not target.startswith(("/", "https://", "http://")):
        raise ValueError("use an absolute path or HTTP(S) URL")
    if args.run and not target:
        raise ValueError("a target is required for --run")
    if args.run and os.geteuid() != 0:
        raise ValueError("the transient system unit requires a privileged controller")
    directory = "/srv"
    if target and target.startswith("/"):
        path = Path(target).resolve(strict=True)
        directory = str(path if path.is_dir() else path.parent)
    site = target == "prototype:web" or (target and target.startswith("/") and
                                        (path.is_dir() or path.suffix.lower() in (".html", ".htm")))
    resource = f"port-{args.port}" if site else None
    with reserve(directory, managed=True, resource=resource, execute=args.run) as (stats, admission):
        report = assess(stats)
        report.update(admission)
        unit = UNIT if not admission["slot"] else "open-sandbox-vps-2.service"
        required = TOOLS + (("curl",) if target and target.startswith(("http://", "https://")) else ())
        missing = [name for name in required if not shutil.which(name)]
        if not Path("/sys/fs/cgroup/cgroup.controllers").is_file():
            missing.append("cgroup-v2")
        if not Path("/run/systemd/system").is_dir():
            missing.append("systemd")
        report.update(missing=missing, volume=directory, unit=unit,
                      output="ephemeral", timeoutSeconds=min(args.timeout, 55))
        blocked = bool(missing or report["constraints"])
        report["status"] = "deferred" if blocked else "eligible"
        if blocked:
            report["recommendation"] = "prefer-wsl2"
            if report["activeJobs"]:
                report["status"] = "busy"
        print(json.dumps(report), flush=True)
        if not args.run:
            return 0
        if blocked:
            return 75
        return subprocess.run(service_command(target, args.timeout, args.port, unit),
                              stdin=subprocess.DEVNULL, timeout=75).returncode
