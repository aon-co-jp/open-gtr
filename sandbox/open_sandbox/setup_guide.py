"""Local setup recommendations. Installation commands are displayed only."""
import os
from pathlib import Path
import platform
import shutil
import subprocess


def sdk_tool(name):
    found = shutil.which(name)
    if found:
        return found
    roots = [os.getenv("ANDROID_HOME"), os.getenv("ANDROID_SDK_ROOT")]
    if os.getenv("LOCALAPPDATA"):
        roots.append(Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk")
    roots.extend([Path.home() / "Android/Sdk", Path.home() / "Library/Android/sdk"])
    for root in filter(None, roots):
        path = Path(root) / ("platform-tools" if name == "adb" else "emulator") / name
        if os.name == "nt":
            path = path.with_suffix(".exe")
        if path.is_file():
            return str(path)
    return None


def probe(*args):
    try:
        result = subprocess.run(args, capture_output=True, timeout=12, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if result.returncode:
        return None
    raw = result.stdout
    return raw.decode("utf-16-le" if b"\0" in raw else "utf-8", "replace").strip()


def android_guide():
    adb = sdk_tool("adb")
    if not adb:
        yield "Android SDK Platform Tools を導入して再診断してください。https://developer.android.com/tools/releases/platform-tools"
    else:
        listing = probe(adb, "devices")
        if listing is None:
            yield "ADB の応答がありません。adb devices で接続を確認してください。"
        rows = [s.split() for s in (listing or "").splitlines() if len(s.split()) >= 2]
        ready = [r[0] for r in rows if r[1] == "device"]
        if any(r[1] == "unauthorized" for r in rows):
            yield "未承認の端末があります。端末を解除し、信頼する PC のみ USB デバッグを許可してください。"
        if any(r[1] == "offline" for r in rows):
            yield "オフライン端末を再接続し、adb devices で状態を確認してください。"
        if any(r[1] == "no" and "permissions" in r for r in rows):
            yield "USB のアクセス権を確認してください。https://developer.android.com/studio/run/device"
        for serial in sorted(ready, key=lambda s: s.startswith("emulator-")):
            kind = "エミュレーター" if serial.startswith("emulator-") else "接続端末"
            yield f"{kind}を診断: open-sandbox diagnose android --serial {serial}"
        if ready:
            return
    yield "実機は開発者向けオプションで USB デバッグを有効にし、データ通信対応ケーブルで接続してください。"
    emulator = sdk_tool("emulator")
    names = probe(emulator, "-list-avds") if emulator else None
    if names:
        for name in names.splitlines():
            yield f"Android Studio の Device Manager で {name} を起動し、再診断してください。"
    else:
        yield "実機がなければ Android Studio の SDK Manager で Android Emulator を導入し、Device Manager → Create Device で仮想端末を作成してください。https://developer.android.com/studio/run/managing-avds"


def guide():
    if platform.system() == "Windows":
        yield "Windows アプリ（実験的）: 通常権限で専用フォルダー内の自己完結型 EXE を指定してください。"
        yield r'open-sandbox windows-run --output .\result .\app\sample.exe'
        yield "入力フォルダーは読み取り専用です。出力先は別の書き込み可能な場所を指定してください。"
        wsl = shutil.which("wsl.exe")
        distros = probe(wsl, "--list", "--quiet") if wsl else None
        if distros:
            yield f"WSL 登録済み: {', '.join(distros.splitlines())}。wsl --list --verbose でバージョンを確認してください。"
        else:
            yield "WSL の登録を確認できません。管理者 PowerShell で wsl --status を確認し、未導入なら wsl --install -d Ubuntu を実行後、指示に従い再起動してください。https://learn.microsoft.com/windows/wsl/install"
    elif platform.system() == "Linux":
        missing = [p for p in ("bwrap", "prlimit") if not shutil.which(p)]
        if missing:
            yield "不足: " + ", ".join(missing) + "。Ubuntu/Debian では sudo apt install bubblewrap util-linux"
    else:
        yield "この OS ではプラグインの隔離実行は未対応です。"
    yield from android_guide()
