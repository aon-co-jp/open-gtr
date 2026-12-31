"""Cross-process admission for local work and managed systemd jobs."""
from contextlib import contextmanager, ExitStack
import errno
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
import time

from .capacity import MIB, assess, measure


class BusyError(ValueError):
    pass


def local_stats(directory):
    if os.name != "nt":
        return measure(directory)
    import ctypes
    fields = (ctypes.c_uint64 * 8)()
    ctypes.c_uint32.from_buffer(fields).value = ctypes.sizeof(fields)
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(fields)):
        raise ctypes.WinError()
    return {"MemAvailable": fields[2], "groupHeadroom": None,
            "diskAvailable": min(shutil.disk_usage(directory).free,
                                 shutil.disk_usage(tempfile.gettempdir()).free)}


def budget(stats, managed, cpus):
    room = stats["MemAvailable"]
    if stats["groupHeadroom"] is not None:
        room = min(room, stats["groupHeadroom"])
    available = {
        "memory": (room - 512*MIB) // ((128 if managed else 1024)*MIB),
        "disk": (stats["diskAvailable"] - (10240 if managed else 256)*MIB) // (256*MIB),
        "cpu": max(1, cpus - 1),
        "parallelism": 2 if managed else 4,
    }
    if managed and "swap" in assess(stats)["constraints"]:
        available["swap"] = 0
    if "idleFraction" in stats:
        available["cpu"] = min(available["cpu"], int(cpus * stats["idleFraction"] * 2))
    return available


def cpu_times():
    if os.name == "nt":
        import ctypes
        idle, kernel, user = (ctypes.c_uint64() for _ in range(3))
        if not ctypes.windll.kernel32.GetSystemTimes(ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user)):
            raise ctypes.WinError()
        return idle.value, kernel.value + user.value
    with open("/proc/stat") as stream:
        fields = list(map(int, stream.readline().split()[1:9]))
    return fields[3], sum(fields)


def lock_file(path, blocking=False):
    stream = path.open("a+b")
    try:
        stream.seek(0)
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(stream.fileno(), msvcrt.LK_LOCK if blocking else msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(stream, fcntl.LOCK_EX | (0 if blocking else fcntl.LOCK_NB))
    except OSError as error:
        stream.close()
        if not blocking and error.errno in (errno.EACCES, errno.EAGAIN):
            return None
        raise
    return stream


def lock_root(managed):
    if managed:
        return Path("/run/open-sandbox-admission")
    if os.name == "nt":
        return Path(tempfile.gettempdir()) / "open-sandbox-admission"
    return Path("/tmp") / f"open-sandbox-admission-{os.getuid()}"


@contextmanager
def reserve(directory, *, managed=False, resource=None, execute=True):
    root = lock_root(managed)
    root.mkdir(mode=0o700, exist_ok=True)
    if root.is_symlink() or (os.name != "nt" and
                             (root.stat().st_uid != os.getuid() or root.stat().st_mode & 0o077)):
        raise BusyError("invalid admission directory")
    idle0, total0 = cpu_times()
    time.sleep(0.1)
    idle1, total1 = cpu_times()
    with ExitStack() as held:
        # Only the measurement and reservation are serialized, never the workload.
        with lock_file(root / "gate", blocking=True), ExitStack() as unused:
            stats = measure(directory) if managed else local_stats(directory)
            if total1 > total0:
                stats["idleFraction"] = (idle1 - idle0) / (total1 - total0)
            cpus = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count() or 1
            limits = budget(stats, managed, cpus)
            free = {}
            for index in range(limits["parallelism"]):
                handle = lock_file(root / f"slot-{index}")
                if handle is not None:
                    free[index] = handle
            active = limits["parallelism"] - len(free)
            reasons = [name for name, value in limits.items() if value <= active]
            slot = min(free, default=None)
            for index, handle in free.items():
                (held if execute and index == slot else unused).enter_context(handle)
            resources = resource if isinstance(resource, tuple) else (resource,)
            stripes = {hashlib.sha256(item.encode()).hexdigest()[:3] for item in resources if item}
            for stripe in sorted(stripes):
                if reasons or not execute:
                    break
                # Fixed number of stripes bounds metadata growth across runs.
                handle = lock_file(root / f"resource-{stripe}")
                if handle is None:
                    reasons.append("resource")
                else:
                    held.enter_context(handle)
            report = {"activeJobs": active, "capacity": max(0, min(limits.values())),
                      "constraints": reasons, "slot": None if reasons else slot}
        yield stats, report


@contextmanager
def local_job(output, port=None):
    path = Path(output).expanduser().resolve()
    directory = path
    while not directory.exists() and directory != directory.parent:
        directory = directory.parent
    resources = (os.path.normcase(str(path)), f"port-{port}" if port else None)
    with reserve(directory, resource=resources) as (_, report):
        if report["constraints"]:
            raise BusyError("job deferred: " + ", ".join(report["constraints"]))
        yield report
