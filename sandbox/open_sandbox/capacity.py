"""Shared VPS admission policy and Linux measurements."""


def measure(directory):
    import os
    from pathlib import Path
    mem = {}
    for line in Path('/proc/meminfo').read_text().splitlines():
        key, value = line.split(':', 1)
        if key in ('MemTotal', 'MemAvailable', 'SwapTotal', 'SwapFree'):
            mem[key] = int(value.split()[0]) * 1024
    disk = os.statvfs(directory)
    info = dict(mem, diskTotal=disk.f_blocks*disk.f_frsize,
                diskUsed=(disk.f_blocks-disk.f_bfree)*disk.f_frsize,
                diskAvailable=disk.f_bavail*disk.f_frsize)
    root = Path('/sys/fs/cgroup')
    limits = []
    for line in Path('/proc/self/cgroup').read_text().splitlines():
        if line.startswith('0::/'):
            group = root / line[4:]
            while group != root and root in group.parents:
                for key in ('memory.max', 'memory.high'):
                    f = group / key
                    if f.is_file() and (value := f.read_text().strip()) != 'max':
                        limits.append(max(0, int(value)-int((group/'memory.current').read_text())))
                group = group.parent
    info['groupHeadroom'] = min(limits, default=None)
    return info


MIB = 1024**2


def assess(stats):
    room = stats["MemAvailable"]
    if stats["groupHeadroom"] is not None:
        room = min(room, stats["groupHeadroom"])
    reasons = []
    if room < 640*MIB:
        reasons.append("memory")
    if stats["SwapTotal"] and stats["SwapFree"] < min(256*MIB, stats["SwapTotal"]//4):
        reasons.append("swap")
    if stats["diskAvailable"] < 10*1024*MIB + 256*MIB:
        reasons.append("disk")
    return {"recommendation": "prefer-wsl2" if reasons else "consider-one-small-job",
            "constraints": reasons, "effectiveAvailableMiB": round(room/MIB, 1),
            "measurementsBytes": stats}
