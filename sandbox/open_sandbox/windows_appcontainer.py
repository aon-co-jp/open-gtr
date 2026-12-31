"""Windows AppContainer process backend for self-contained plugins."""
from __future__ import annotations

import ctypes
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from ctypes import wintypes
from pathlib import Path
from typing import Any


class WindowsSandboxError(RuntimeError):
    pass


class SID_AND_ATTRIBUTES(ctypes.Structure):
    _fields_ = [("Sid", wintypes.LPVOID), ("Attributes", wintypes.DWORD)]


class SECURITY_CAPABILITIES(ctypes.Structure):
    _fields_ = [("AppContainerSid", wintypes.LPVOID), ("Capabilities", ctypes.POINTER(SID_AND_ATTRIBUTES)),
                ("CapabilityCount", wintypes.DWORD), ("Reserved", wintypes.DWORD)]


class STARTUPINFOW(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("lpReserved", wintypes.LPWSTR), ("lpDesktop", wintypes.LPWSTR),
                ("lpTitle", wintypes.LPWSTR), ("dwX", wintypes.DWORD), ("dwY", wintypes.DWORD),
                ("dwXSize", wintypes.DWORD), ("dwYSize", wintypes.DWORD), ("dwXCountChars", wintypes.DWORD),
                ("dwYCountChars", wintypes.DWORD), ("dwFillAttribute", wintypes.DWORD), ("dwFlags", wintypes.DWORD),
                ("wShowWindow", wintypes.WORD), ("cbReserved2", wintypes.WORD), ("lpReserved2", wintypes.LPVOID),
                ("hStdInput", wintypes.HANDLE), ("hStdOutput", wintypes.HANDLE), ("hStdError", wintypes.HANDLE)]


class STARTUPINFOEXW(ctypes.Structure):
    _fields_ = [("StartupInfo", STARTUPINFOW), ("lpAttributeList", wintypes.LPVOID)]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [("hProcess", wintypes.HANDLE), ("hThread", wintypes.HANDLE),
                ("dwProcessId", wintypes.DWORD), ("dwThreadId", wintypes.DWORD)]


class JOBOBJECT_BASIC_LIMIT_INFORMATION(ctypes.Structure):
    _fields_ = [("PerProcessUserTimeLimit", ctypes.c_longlong), ("PerJobUserTimeLimit", ctypes.c_longlong),
                ("LimitFlags", wintypes.DWORD), ("MinimumWorkingSetSize", ctypes.c_size_t),
                ("MaximumWorkingSetSize", ctypes.c_size_t), ("ActiveProcessLimit", wintypes.DWORD),
                ("Affinity", ctypes.c_size_t), ("PriorityClass", wintypes.DWORD), ("SchedulingClass", wintypes.DWORD)]


class IO_COUNTERS(ctypes.Structure):
    _fields_ = [(name, ctypes.c_ulonglong) for name in
                ("ReadOperationCount", "WriteOperationCount", "OtherOperationCount", "ReadTransferCount", "WriteTransferCount", "OtherTransferCount")]


class JOBOBJECT_EXTENDED_LIMIT_INFORMATION(ctypes.Structure):
    _fields_ = [("BasicLimitInformation", JOBOBJECT_BASIC_LIMIT_INFORMATION), ("IoInfo", IO_COUNTERS),
                ("ProcessMemoryLimit", ctypes.c_size_t), ("JobMemoryLimit", ctypes.c_size_t),
                ("PeakProcessMemoryUsed", ctypes.c_size_t), ("PeakJobMemoryUsed", ctypes.c_size_t)]


def _check(ok: Any, action: str) -> None:
    if not ok:
        raise WindowsSandboxError(f"{action} failed with Windows error {ctypes.get_last_error()}")


def _stage_workspace(source: Path, staged: Path) -> None:
    """Copy source into staged in a single pass: reject symlinks, skip bytecode caches.

    The AppContainer ACE must already be granted on the (empty) staged root with
    (OI)(CI), so every created file/dir inherits it and no recursive icacls is needed.
    """
    staged.mkdir(parents=True, exist_ok=True)
    stack = [(source, staged)]
    while stack:
        src_dir, dst_dir = stack.pop()
        with os.scandir(src_dir) as entries:
            for entry in entries:
                if entry.is_symlink():
                    raise WindowsSandboxError("plugin workspace cannot contain symlinks")
                if entry.is_dir(follow_symlinks=False):
                    if entry.name == "__pycache__":
                        continue
                    target = dst_dir / entry.name
                    target.mkdir(exist_ok=True)
                    stack.append((Path(entry.path), target))
                elif entry.name.endswith(".pyc"):
                    continue
                else:
                    shutil.copyfile(entry.path, dst_dir / entry.name)


def _grant_access(path: Path, sid: str, rights: str, recursive: bool = True) -> None:
    flags = ["/T", "/C"] if recursive else ["/C"]
    result = subprocess.run(["icacls.exe", str(path), "/grant", f"*{sid}:(OI)(CI){rights}", *flags],
                            capture_output=True, text=True, timeout=30, check=False)
    if result.returncode != 0:
        raise WindowsSandboxError(f"could not grant temporary AppContainer access: {result.stderr[-1000:]}")


def _profile_sid(name: str) -> tuple[Any, str]:
    userenv = ctypes.WinDLL("userenv", use_last_error=True)
    userenv.CreateAppContainerProfile.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.LPCWSTR,
                                                   wintypes.LPVOID, wintypes.DWORD, ctypes.POINTER(wintypes.LPVOID)]
    userenv.CreateAppContainerProfile.restype = ctypes.c_long
    userenv.DeriveAppContainerSidFromAppContainerName.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.LPVOID)]
    userenv.DeriveAppContainerSidFromAppContainerName.restype = wintypes.LONG
    sid = wintypes.LPVOID()
    capabilities = None
    result = userenv.CreateAppContainerProfile(name, name, "open-sandbox isolated plugin", capabilities, 0, ctypes.byref(sid))
    if result & 0xFFFFFFFF == 0x800700B7:  # profile already exists
        derive_result = userenv.DeriveAppContainerSidFromAppContainerName(name, ctypes.byref(sid))
        if derive_result != 0:
            raise WindowsSandboxError(f"derive AppContainer SID failed with HRESULT 0x{derive_result & 0xFFFFFFFF:08x}")
    elif result != 0:
        raise WindowsSandboxError(f"create AppContainer profile failed with HRESULT 0x{result & 0xFFFFFFFF:08x}")
    advapi = ctypes.WinDLL("advapi32", use_last_error=True)
    string_sid = wintypes.LPWSTR()
    advapi.ConvertSidToStringSidW.argtypes = [wintypes.LPVOID, ctypes.POINTER(wintypes.LPWSTR)]
    advapi.ConvertSidToStringSidW.restype = wintypes.BOOL
    _check(advapi.ConvertSidToStringSidW(sid, ctypes.byref(string_sid)), "convert AppContainer SID")
    sid_text = string_sid.value
    kernel = ctypes.WinDLL("kernel32")
    kernel.LocalFree.argtypes = [wintypes.HLOCAL]
    kernel.LocalFree(string_sid)
    return sid, sid_text


def _launch(executable: Path, command: list[str], cwd: Path, sid: Any, network: bool, timeout: int) -> int:
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateJobObjectW.argtypes = [wintypes.LPVOID, wintypes.LPCWSTR]
    kernel.CreateJobObjectW.restype = wintypes.HANDLE
    kernel.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, wintypes.LPVOID, wintypes.DWORD]
    kernel.SetInformationJobObject.restype = wintypes.BOOL
    kernel.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    kernel.AssignProcessToJobObject.restype = wintypes.BOOL
    kernel.ResumeThread.argtypes = [wintypes.HANDLE]
    kernel.ResumeThread.restype = wintypes.DWORD
    kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    kernel.WaitForSingleObject.restype = wintypes.DWORD
    kernel.GetExitCodeProcess.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
    kernel.GetExitCodeProcess.restype = wintypes.BOOL
    kernel.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
    kernel.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    initialize = kernel.InitializeProcThreadAttributeList
    initialize.argtypes = [wintypes.LPVOID, wintypes.DWORD, wintypes.DWORD, ctypes.POINTER(ctypes.c_size_t)]
    initialize.restype = wintypes.BOOL
    kernel.UpdateProcThreadAttribute.argtypes = [wintypes.LPVOID, wintypes.DWORD, ctypes.c_size_t,
                                                  wintypes.LPVOID, ctypes.c_size_t, wintypes.LPVOID,
                                                  ctypes.POINTER(ctypes.c_size_t)]
    kernel.UpdateProcThreadAttribute.restype = wintypes.BOOL
    kernel.CreateProcessW.argtypes = [wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.LPVOID, wintypes.LPVOID,
                                      wintypes.BOOL, wintypes.DWORD, wintypes.LPVOID, wintypes.LPCWSTR,
                                      wintypes.LPVOID, ctypes.POINTER(PROCESS_INFORMATION)]
    kernel.CreateProcessW.restype = wintypes.BOOL
    advapi = ctypes.WinDLL("advapi32", use_last_error=True)
    capability_sids = []
    if network:
        convert_sid = advapi.ConvertStringSidToSidW
        convert_sid.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.LPVOID)]
        convert_sid.restype = wintypes.BOOL
        for value in ("S-1-15-3-1",):
            capability_sid = wintypes.LPVOID()
            _check(convert_sid(value, ctypes.byref(capability_sid)), "create network capability SID")
            capability_sids.append(capability_sid)
    capability_array = (SID_AND_ATTRIBUTES * len(capability_sids))(
        *(SID_AND_ATTRIBUTES(item, 0x00000004) for item in capability_sids)) if capability_sids else None
    caps = SECURITY_CAPABILITIES(sid, capability_array, len(capability_sids), 0)
    size = ctypes.c_size_t()
    initialize(None, 1, 0, ctypes.byref(size))
    attr = ctypes.create_string_buffer(size.value)
    _check(initialize(attr, 1, 0, ctypes.byref(size)), "initialize process attribute list")
    _check(kernel.UpdateProcThreadAttribute(attr, 0, ctypes.c_size_t(0x00020009), ctypes.byref(caps),
                                            ctypes.sizeof(caps), None, None), "set AppContainer process attribute")
    command_line = ctypes.create_unicode_buffer(subprocess.list2cmdline(command))
    startup = STARTUPINFOEXW()
    startup.StartupInfo.cb = ctypes.sizeof(startup)
    startup.lpAttributeList = ctypes.cast(attr, wintypes.LPVOID)
    process = PROCESS_INFORMATION()
    flags = 0x00080004  # EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED
    _check(kernel.CreateProcessW(str(executable), command_line, None, None, False, flags, None,
                                 str(cwd), ctypes.byref(startup), ctypes.byref(process)), "create AppContainer process")
    job = kernel.CreateJobObjectW(None, None)
    resumed = False
    try:
        _check(bool(job), "create plugin job object")
        limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION()
        limits.BasicLimitInformation.LimitFlags = 0x00002000 | 0x00000100 | 0x00000008
        limits.BasicLimitInformation.ActiveProcessLimit = 32
        limits.ProcessMemoryLimit = 1024 * 1024 * 1024
        _check(kernel.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)), "set plugin job limits")
        _check(kernel.AssignProcessToJobObject(job, process.hProcess), "assign plugin to job")
        _check(kernel.ResumeThread(process.hThread) != 0xFFFFFFFF, "resume AppContainer process")
        resumed = True
        wait = kernel.WaitForSingleObject(process.hProcess, timeout * 1000)
        if wait == 0x00000102:
            _check(kernel.TerminateJobObject(job, 124), "terminate timed-out plugin job")
            _check(kernel.WaitForSingleObject(process.hProcess, 5000) == 0,
                   "wait for timed-out AppContainer process to exit")
            raise WindowsSandboxError("plugin exceeded its wall-clock timeout")
        _check(wait == 0, "wait for AppContainer process")
        code = wintypes.DWORD()
        _check(kernel.GetExitCodeProcess(process.hProcess, ctypes.byref(code)), "read plugin exit code")
        return int(code.value)
    finally:
        if not resumed:
            kernel.TerminateProcess(process.hProcess, 125)
        kernel.CloseHandle(process.hThread)
        kernel.CloseHandle(process.hProcess)
        if job:
            kernel.CloseHandle(job)
        kernel.DeleteProcThreadAttributeList(attr)
        for capability_sid in capability_sids:
            kernel.LocalFree(capability_sid)


def run_windows_plugin(manifest: dict[str, Any], workspace: Path, output: Path, timeout: int) -> dict[str, Any]:
    from .admission import BusyError, local_job
    try:
        with local_job(output) as admission:
            return {**_run_windows(manifest, workspace, output, timeout), "admission": admission}
    except BusyError as exc:
        raise WindowsSandboxError(str(exc)) from exc


def _run_windows(manifest, workspace, output, timeout):
    if not isinstance(timeout, int) or timeout < 1 or timeout > 3600:
        raise WindowsSandboxError("plugin timeout must be between 1 and 3600 seconds")
    source = workspace.resolve(strict=True)
    if not source.is_dir():
        raise WindowsSandboxError("workspace must be a directory")
    out = output.expanduser().absolute()
    if out == source or source in out.parents or out in source.parents:
        raise WindowsSandboxError("plugin output must be separate from the workspace")
    if out.exists() and (out.is_symlink() or not out.is_dir()):
        raise WindowsSandboxError("plugin output must be a directory and must not be a symlink")
    out.mkdir(parents=True, exist_ok=True)
    name = manifest["name"]
    profile_name = "OpenSandbox_" + hashlib.sha256(name.encode()).hexdigest()[:24]
    sid, sid_text = _profile_sid(profile_name)
    try:
        with tempfile.TemporaryDirectory(prefix="open-sandbox-plugin-") as temporary:
            base = Path(temporary)
            staged = base / "workspace"
            target_out = base / "output"
            target_out.mkdir()
            raw_command = list(manifest["command"])
            requested_exe = Path(raw_command[0])
            exe = (source / requested_exe).resolve() if not requested_exe.is_absolute() else requested_exe.resolve()
            try:
                relative_exe = exe.relative_to(source)
            except ValueError as exc:
                raise WindowsSandboxError("Windows plugin executable must be inside the workspace") from exc
            if not exe.is_file():
                raise WindowsSandboxError("Windows plugin executable was not found in the workspace")
            staged_exe = staged / relative_exe
            command = [str(staged_exe), *[arg.replace("{workspace}", str(staged)).replace("{output}", str(target_out)) for arg in raw_command[1:]]]
            staged.mkdir()
            _grant_access(staged, sid_text, "RX", recursive=False)  # children inherit
            _grant_access(target_out, sid_text, "M", recursive=False)
            _stage_workspace(source, staged)
            exit_code = _launch(staged_exe, command, staged, sid, bool(manifest.get("network", False)), timeout)
            for item in target_out.rglob("*"):
                if item.is_symlink():
                    raise WindowsSandboxError("plugin output contains a symlink")
            for item in target_out.iterdir():
                target = out / item.name
                if item.is_dir():
                    shutil.copytree(item, target, dirs_exist_ok=True)
                else:
                    shutil.copy2(item, target)
            return {"plugin": name, "exitCode": exit_code, "networkEnabled": bool(manifest.get("network", False)), "output": str(out),
                    "backend": "Windows AppContainer"}
    finally:
        ctypes.WinDLL("advapi32").FreeSid(sid)
