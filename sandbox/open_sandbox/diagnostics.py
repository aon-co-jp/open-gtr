#!/usr/bin/env python3
"""Read-only host/mobile virtualization diagnostics for open-sandbox."""
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any


def command(args: list[str], timeout: int = 8) -> str | None:
    try:
        result = subprocess.run(args, capture_output=True, text=True, timeout=timeout, check=False)
        return result.stdout if result.returncode == 0 else None
    except (OSError, subprocess.TimeoutExpired):
        return None


def linux_host() -> dict[str, Any]:
    flags = ""
    try:
        flags = Path("/proc/cpuinfo").read_text(errors="replace").lower()
    except OSError:
        pass
    virt = "svm" if "svm" in flags else "vmx" if " vmx" in flags or "\nflags\t\t:" in flags and "vmx" in flags else None
    mem = {}
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            m = re.match(r"^(MemTotal|MemAvailable):\s+(\d+)\s+kB", line)
            if m:
                mem[m.group(1)] = int(m.group(2)) // 1024
    except OSError:
        pass
    def read(path: str) -> str | None:
        try:
            return Path(path).read_text().strip()
        except OSError:
            return None
    cpu_max = read("/sys/fs/cgroup/cpu.max")
    mem_max = read("/sys/fs/cgroup/memory.max")
    cpu_quota_raw = cpu_max
    mem_limit_raw = mem_max
    if cpu_max is None:
        quota_v1 = read("/sys/fs/cgroup/cpu/cpu.cfs_quota_us")
        period_v1 = read("/sys/fs/cgroup/cpu/cpu.cfs_period_us")
        if quota_v1 is not None and period_v1 is not None:
            cpu_quota_raw = f"{quota_v1} {period_v1}"
    if mem_max is None:
        mem_limit_raw = read("/sys/fs/cgroup/memory/memory.limit_in_bytes")
    kvm_api = None
    vcpu_creation = "unknown"
    if os.path.exists("/dev/kvm") and os.access("/dev/kvm", os.R_OK | os.W_OK):
        try:
            import fcntl
            fd = os.open("/dev/kvm", os.O_RDWR)
            try:
                kvm_api = fcntl.ioctl(fd, 0xAE00, 0)
                vm_fd = fcntl.ioctl(fd, 0xAE01, 0)
                try:
                    vcpu_fd = fcntl.ioctl(vm_fd, 0xAE41, 0)
                    os.close(vcpu_fd)
                    vcpu_creation = "yes"
                finally:
                    os.close(vm_fd)
            finally:
                os.close(fd)
        except OSError:
            vcpu_creation = "no"
    quota = None
    if cpu_max and cpu_max != "max":
        try:
            q, period = (int(x) for x in cpu_max.split())
            quota = round(q / period, 2)
        except (ValueError, ZeroDivisionError):
            pass
    elif cpu_quota_raw and cpu_quota_raw != "-1":
        try:
            q, period = (int(x) for x in cpu_quota_raw.split())
            if q > 0:
                quota = round(q / period, 2)
        except (ValueError, ZeroDivisionError):
            pass
    recommendations = []
    if virt is None:
        recommendations.append("The CPU virtualization flag is not visible. Check BIOS/UEFI or the parent VM's nested-virtualization setting.")
    if not os.path.exists("/dev/kvm"):
        recommendations.append("KVM is unavailable here. Check CPU virtualization, the KVM modules, and whether this OS is itself a VM without nested virtualization.")
    elif not os.access("/dev/kvm", os.R_OK | os.W_OK):
        recommendations.append("KVM exists but this user cannot access it. Ask the administrator to review the kvm group and device permissions.")
    if not recommendations:
        recommendations.append("CPU virtualization and /dev/kvm are visible. Use cgroup limits and a VM-backed backend for untrusted workloads.")
    return {
        "platform": "linux",
        "cpu": {"logicalProcessorsVisible": os.cpu_count(), "virtualizationFlag": virt or "unknown"},
        "memoryMB": {"total": mem.get("MemTotal"), "available": mem.get("MemAvailable")},
        "virtualization": {"kvmDevice": os.path.exists("/dev/kvm"), "kvmAccessible": os.access("/dev/kvm", os.R_OK | os.W_OK), "kvmApiVersion": kvm_api, "kvmOperational": kvm_api == 12, "virtualCpuCreation": vcpu_creation},
        "resourceLimits": {"cpuQuotaCores": quota, "memoryMaxRaw": mem_limit_raw, "cpuMaxRaw": cpu_quota_raw},
        "recommendations": recommendations,
    }


def macos_host() -> dict[str, Any]:
    hv = command(["sysctl", "-n", "kern.hv_support"])
    ncpu = command(["sysctl", "-n", "hw.ncpu"])
    memory = command(["sysctl", "-n", "hw.memsize"])
    total_mb = int(memory.strip()) // (1024 * 1024) if memory and memory.strip().isdigit() else None
    hv_ok = hv.strip() == "1" if hv else None
    guidance = (
        ["Hypervisor.framework support is available. VM creation also requires the app entitlement and runtime validation."]
        if hv_ok else
        ["Hypervisor.framework support was not confirmed. Check Mac model/OS support and the app's hypervisor entitlement."]
    )
    return {
        "platform": "macos",
        "cpu": {"logicalProcessorsVisible": int(ncpu.strip()) if ncpu and ncpu.strip().isdigit() else None},
        "memoryMB": {"total": total_mb, "available": None},
        "virtualization": {"hypervisorFrameworkSupport": "yes" if hv_ok else "no" if hv_ok is False else "unknown"},
        "recommendations": guidance,
    }


def android_form_factor(characteristics, features, config=""):
    tags = {x.strip().lower() for x in (characteristics or "").split(",")}
    if "tv" in tags or any(key in (features or "").lower() for key in
                           ("android.software.leanback", "android.hardware.type.television")):
        return "tv"
    if "tablet" in tags:
        return "tablet"
    if "phone" in tags:
        return "phone"
    width = re.search(r'(?:^|-)sw([0-9]+)dp(?:-|$)', config or "")
    if width:
        return "tablet" if int(width.group(1)) >= 600 else "phone"
    return "unknown"


def android_target(serial: str | None) -> dict[str, Any]:
    from .setup_guide import sdk_tool
    adb = sdk_tool("adb")
    if not adb:
        return {"platform": "android", "status": "unavailable", "recommendations": ["Install Android Platform Tools on the host and connect/authorize a device or emulator."]}
    listing = command([adb, "devices"])
    devices = [line.split()[0] for line in (listing or "").splitlines()[1:] if line.strip() and "\tdevice" in line]
    selected = serial or (devices[0] if len(devices) == 1 else None)
    if selected not in devices:
        return {"platform": "android", "status": "device-required" if not devices else "serial-required", "devices": devices, "recommendations": ["Connect and authorize one Android device/emulator, or pass --serial SERIAL."]}
    def adb_out(*args: str) -> str | None:
        return command([adb, "-s", selected, "shell", *args])
    props = {key: (adb_out("getprop", key) or "").strip() for key in
             ("ro.product.model", "ro.product.device", "ro.build.version.release", "ro.build.version.sdk", "ro.product.cpu.abi")}
    features = adb_out("pm", "list", "features") or ""
    meminfo = adb_out("cat", "/proc/meminfo") or ""
    total = re.search(r"MemTotal:\s+(\d+)\s+kB", meminfo)
    kind = android_form_factor(adb_out("getprop", "ro.build.characteristics"), features,
                               adb_out("am", "get-config"))
    is_tv = kind == "tv"
    avf = "android.software.virtualization_framework" in features.lower()
    guidance = []
    if avf:
        guidance.append("The AVF package feature is advertised. Confirm protected/non-protected VM capability with the device VirtualMachineManager API.")
    elif props.get("ro.product.cpu.abi", "").startswith("arm64"):
        guidance.append("No AVF package feature was advertised. AVF is device/build dependent; verify VirtualMachineManager availability rather than assuming from ARM64 alone.")
    else:
        guidance.append("AVF generally requires supported ARM64 devices; this device does not advertise a compatible AVF feature.")
    guidance.append("Android app tests should run on an emulator or authorized device; an ordinary app cannot infer unrestricted KVM access from CPU flags.")
    return {
        "platform": "android-tv" if is_tv else "android",
        "device": {"serial": selected, **props, "formFactor": kind, "virtualizationFrameworkFeature": avf},
        "memoryMB": {"total": int(total.group(1)) // 1024 if total else None},
        "virtualization": {"androidVirtualizationFrameworkFeature": "yes" if avf else "no"},
        "recommendations": guidance,
    }


def apple_mobile(kind: str) -> dict[str, Any]:
    if platform.system() != "Darwin":
        return {"platform": kind, "status": "host-required", "recommendations": ["Apple mobile app execution requires a Mac with Xcode. iOS/iPadOS do not expose a general-purpose VM framework to ordinary apps."]}
    xcrun = shutil.which("xcrun")
    if not xcrun:
        return {"platform": kind, "status": "xcode-required", "recommendations": ["Install Xcode and its command-line tools, then run xcrun simctl list devices available."]}
    listing = command([xcrun, "simctl", "list", "devices", "available"])
    devices = []
    for line in (listing or "").splitlines():
        m = re.search(r"^\s*(iPhone|iPad).*?\(([0-9A-Fa-f-]{20,})\)\s+\(Booted\)", line)
        if m:
            devices.append({"name": line.strip().split(" (")[0], "state": "booted"})
    return {
        "platform": kind,
        "status": "simulator-available" if devices else "no-booted-simulator",
        "devices": devices,
        "virtualization": {"onDeviceGeneralPurposeVm": "not available to ordinary iOS/iPadOS apps"},
        "recommendations": ["Use Xcode Simulator on macOS for app tests, or an authorized physical device with Xcode tooling. The phone/tablet itself is not the VM host."],
    }


def diagnose(target: str, serial: str | None = None) -> dict[str, Any]:
    if target == "host":
        if platform.system() == "Linux":
            return linux_host()
        if platform.system() == "Darwin":
            return macos_host()
        if platform.system() == "Windows":
            script = Path(__file__).with_name("diagnose-windows.ps1")
            output = command(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(script), "-Json"], timeout=30)
            if output:
                try:
                    return json.loads(output)
                except json.JSONDecodeError:
                    pass
            return {"platform": "windows", "status": "diagnostic-failed", "recommendations": ["Run diagnose-windows.ps1 directly and inspect PowerShell/CIM availability."]}
        return {"platform": platform.system().lower(), "status": "unsupported", "recommendations": ["This host OS has no diagnostic adapter yet."]}
    if target in ("android", "android-tv"):
        return android_target(serial)
    if target in ("iphone", "ipad"):
        return apple_mobile(target)
    raise ValueError(target)


from .history import create_snapshot, list_snapshots, restore_snapshot
from .plugins import PluginError, install_plugin, list_plugins, registered_manifest, run_plugin
from .sessions import SessionError, create_session, list_sessions, run_in_session, stop_session


def main() -> int:
    argv = sys.argv[1:]
    known = {"batch", "vps", "auto", "setup", "windows-run", "diagnose", "snapshot", "history", "restore", "plugin-run", "plugin-install", "plugin-list",
             "session-create", "session-list", "session-run", "session-stop"}
    if argv and argv[0] not in known and not argv[0].startswith("-"):
        argv = ["diagnose", *argv]
    parser = argparse.ArgumentParser(description="Virtualization diagnostics and safe workspace history")
    sub = parser.add_subparsers(dest="action", required=True)
    from .auto_target import dispatch, options
    options(sub.add_parser("auto", help="select a runtime; pass --run for execution"))
    batch = sub.add_parser("batch", help="plan or concurrently run local jobs from a JSON array")
    batch.add_argument("file", type=Path)
    batch.add_argument("--workers", type=int, default=4)
    batch.add_argument("--output", type=Path, default=Path("batch-output"))
    batch.add_argument("--run", action="store_true")
    vps = sub.add_parser("vps", help="check capacity or run one transient Linux job")
    vps.add_argument("target", nargs="?")
    vps.add_argument("--run", action="store_true")
    vps.add_argument("--timeout", type=int, default=55)
    vps.add_argument("--port", type=int, default=8080)
    setup = sub.add_parser("setup", help="check tools and suggest setup without installing software")
    setup.add_argument("--project", type=Path, default=Path.cwd())
    setup.add_argument("--latest", action="store_true", help="refresh upstream release tags over Git")
    setup.add_argument("--google", action="store_true", help="open official-site Google searches and refresh tags")
    win = sub.add_parser("windows-run", help="stage the EXE's entire directory in AppContainer (experimental)")
    win.add_argument("--output", required=True, type=Path)
    win.add_argument("--timeout", type=int, default=120)
    win.add_argument("exe", type=Path)
    win.add_argument("arguments", nargs=argparse.REMAINDER)
    diag = sub.add_parser("diagnose", help="inspect host virtualization or a mobile test target")
    diag.add_argument("target", choices=("host", "android", "android-tv", "iphone", "ipad"))
    diag.add_argument("--serial", help="ADB serial for an Android phone, tablet, TV, or emulator")
    diag.add_argument("--human", action="store_true", help="print a readable summary instead of JSON")
    snap = sub.add_parser("snapshot", help="create a checksummed workspace history point")
    snap.add_argument("--session", required=True)
    snap.add_argument("--workspace", required=True)
    snap.add_argument("--store", required=True)
    snap.add_argument("--label", default="")
    hist = sub.add_parser("history", help="list saved snapshot points")
    hist.add_argument("--session", required=True)
    hist.add_argument("--store", required=True)
    restore = sub.add_parser("restore", help="restore a history point to a new or explicitly replaced directory")
    restore.add_argument("--session", required=True)
    restore.add_argument("--id", required=True)
    restore.add_argument("--store", required=True)
    restore.add_argument("--destination", required=True)
    restore.add_argument("--replace", action="store_true", help="move the current destination aside before restore")
    plugin = sub.add_parser("plugin-run", help="run a plugin in a Linux bubblewrap or Windows AppContainer sandbox")
    selector = plugin.add_mutually_exclusive_group(required=True)
    selector.add_argument("--manifest")
    selector.add_argument("--name")
    plugin.add_argument("--store", default=str(Path.home() / ".open-sandbox" / "plugins"))
    plugin.add_argument("--workspace", required=True)
    plugin.add_argument("--output", required=True)
    plugin.add_argument("--timeout", type=int, default=120)
    install = sub.add_parser("plugin-install", help="register a plugin manifest in the local plugin store")
    install.add_argument("--manifest", required=True)
    install.add_argument("--store", default=str(Path.home() / ".open-sandbox" / "plugins"))
    install.add_argument("--replace", action="store_true")
    listing = sub.add_parser("plugin-list", help="list registered plugins")
    listing.add_argument("--store", default=str(Path.home() / ".open-sandbox" / "plugins"))
    session_store = str(Path.home() / ".open-sandbox" / "sessions")
    session_create = sub.add_parser("session-create", help="create an isolated plugin session")
    session_create.add_argument("--name", required=True)
    session_create.add_argument("--workspace", required=True)
    session_create.add_argument("--store", default=session_store)
    session_create.add_argument("--allow-network", action="store_true")
    session_listing = sub.add_parser("session-list", help="list plugin sessions")
    session_listing.add_argument("--store", default=session_store)
    session_run = sub.add_parser("session-run", help="run a registered plugin in a session")
    session_run.add_argument("--id", required=True)
    plugin_selector = session_run.add_mutually_exclusive_group(required=True)
    plugin_selector.add_argument("--manifest")
    plugin_selector.add_argument("--plugin")
    session_run.add_argument("--plugin-store", default=str(Path.home() / ".open-sandbox" / "plugins"))
    session_run.add_argument("--store", default=session_store)
    session_run.add_argument("--output-root")
    session_run.add_argument("--timeout", type=int, default=120)
    session_stop = sub.add_parser("session-stop", help="stop accepting runs in a plugin session")
    session_stop.add_argument("--id", required=True)
    session_stop.add_argument("--store", default=session_store)
    args = parser.parse_args(argv)
    from .admission import BusyError
    if args.action == "batch":
        import asyncio
        from .batch import cli
        try:
            return asyncio.run(cli(args))
        except (OSError, ValueError) as exc:
            parser.error(str(exc))
    if args.action == "vps":
        from .vps import handle
        try:
            return handle(args)
        except (ValueError, RuntimeError, OSError, subprocess.SubprocessError) as exc:
            print(f"VPS: {exc}", file=sys.stderr)
            return 2
    if args.action == "auto":
        try:
            return dispatch(args)
        except (ValueError, RuntimeError, OSError, subprocess.SubprocessError) as exc:
            print(f"open-sandbox: {exc}", file=sys.stderr)
            return 75 if isinstance(exc.__cause__, BusyError) or isinstance(exc, BusyError) else 2
    if args.action == "setup":
        from .setup_guide import guide
        from .toolchains import inspect_project
        try:
            tools = inspect_project(args.project, args.latest or args.google, args.google)
        except (OSError, ValueError, TypeError, AttributeError) as exc:
            parser.error(str(exc))
        print(json.dumps(tools, indent=2))
        print("\n".join(guide()))
        return 0
    if args.action == "windows-run":
        from .auto_target import run_exe
        try:
            result = run_exe(args.exe, args.arguments, args.output, args.timeout)
        except (ValueError, RuntimeError, OSError, subprocess.SubprocessError) as exc:
            print(f"AppContainer: {exc}. Check profile creation and folder permissions. No direct execution.", file=sys.stderr)
            return 2
        print(json.dumps(result, ensure_ascii=False))
        return 0 if result["exitCode"] == 0 else 1
    if args.action == "diagnose":
        report = diagnose(args.target, args.serial)
        if args.human:
            print(f"open-sandbox diagnostic: {report.get('platform')} ({report.get('status', 'observed')})")
            for key in ("cpu", "memoryMB", "virtualization", "resourceLimits", "device", "wsl"):
                if key in report:
                    print(f"{key}: {json.dumps(report[key], ensure_ascii=False)}")
            for item in report.get("recommendations", []):
                print(f"- {item}")
        else:
            print(json.dumps(report, ensure_ascii=False, indent=2))
    elif args.action == "snapshot":
        print(json.dumps(create_snapshot(args.workspace, args.store, args.session, args.label), ensure_ascii=False, indent=2))
    elif args.action == "history":
        print(json.dumps(list_snapshots(args.store, args.session), ensure_ascii=False, indent=2))
    elif args.action == "restore":
        print(json.dumps(restore_snapshot(args.store, args.session, args.id, args.destination, args.replace), ensure_ascii=False, indent=2))
    elif args.action == "plugin-install":
        try:
            report = install_plugin(args.manifest, args.store, args.replace)
        except PluginError as exc:
            print(json.dumps({"error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
            return 2
        print(json.dumps(report, ensure_ascii=False, indent=2))
    elif args.action == "plugin-list":
        print(json.dumps(list_plugins(args.store), ensure_ascii=False, indent=2))
    elif args.action == "session-create":
        try:
            report = create_session(args.name, args.workspace, args.store, args.allow_network)
        except SessionError as exc:
            print(json.dumps({"error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
            return 2
        print(json.dumps(report, ensure_ascii=False, indent=2))
    elif args.action == "session-list":
        print(json.dumps(list_sessions(args.store), ensure_ascii=False, indent=2))
    elif args.action == "session-run":
        try:
            manifest = args.manifest or registered_manifest(args.plugin, args.plugin_store)
            report = run_in_session(args.store, args.id, manifest, args.output_root, args.timeout)
        except (SessionError, PluginError) as exc:
            print(json.dumps({"error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
            return 2
        print(json.dumps(report, ensure_ascii=False, indent=2))
    elif args.action == "session-stop":
        try:
            report = stop_session(args.store, args.id)
        except SessionError as exc:
            print(json.dumps({"error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
            return 2
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        try:
            manifest = args.manifest or registered_manifest(args.name, args.store)
            report = run_plugin(manifest, args.workspace, args.output, args.timeout)
        except PluginError as exc:
            print(json.dumps({"error": str(exc)}, ensure_ascii=False, indent=2), file=sys.stderr)
            return 75 if isinstance(exc.__cause__, BusyError) else 2
        print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
