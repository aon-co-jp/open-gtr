# open-sandbox

**open-sandbox** is an experimental local CLI for virtualization diagnostics, workspace history, plugin registration, and isolated plugin runs. Linux uses bubblewrap and prlimit. Windows uses an experimental AppContainer process backend that has not passed runtime verification.

## Primary development stack

The next implementation phase uses **RMojo**, a Rust-built language with no C++ implementation and a Mojo-compatibility goal, for plugin and session orchestration. Its currently implemented syntax is still a partial subset. **RFastAPI** is developed as a standalone Rust FastAPI-compatible application layer. **RFaRea** is a standalone product target that must incorporate the full required RFastAPI and Reaxt functionality and work without either project installed or linked as a runtime dependency. The current session panel is only an initial slice; feature parity is not complete. OS process creation and security policy remain in a small native Rust layer. The CLI and local runtime work without a web listener; browser/WASM is not the process isolation boundary. Python is still the current CLI implementation while this migration proceeds.

`pl2pl ir <dir> --format mojo --out <dir>` converts a supported subset of constant route-handler returns and keeps unsupported dynamic handlers as 501. The separate `pl2pl py2mojo` command applies to local CLI source files by delegating supported constructs to RMojo's partial converter. The plugin-name validation slice now uses that path; the full CLI has not been converted. See [development environment](DEVELOPMENT.md) and [design and release gates](DESIGN.md).

## Windows support status

Windows Sandbox itself is not available on Windows Home. The AppContainer API is a separate Windows process-isolation API. Microsoft documents it for Windows 8 and later desktop clients without listing a Pro-only edition restriction. The current implementation is experimental. In the available Windows runner, `CreateAppContainerProfile` returned `0x80070002` before process creation. A normal Windows Home account passed the token, input read, input write denial and output write checks. Network restrictions remain unverified. Do not use this release as a security boundary for hostile code until the runtime gates in [DESIGN.md](DESIGN.md) pass.

## Environment checks and runtime selection

Startup probes Python candidates. Set `OPEN_SANDBOX_PYTHON` to select an executable. `setup` checks WSL, ADB, Rust, Node.js and selected frameworks. `--latest` fetches the highest three-part numeric upstream Git tag on each invocation. `--google` also opens a browser search restricted to the official site for each detected technology. Tags are update candidates. No dependencies or privileges are changed.

`auto` previews the runtime. Pass `--run` to execute. Self-contained Windows EXEs use AppContainer. Linux ELF files and static sites use bubblewrap on Linux or WSL2. Use a dedicated directory for each app or site. The static preview serves the entire directory temporarily on loopback. URLs are fetched with curl only. `--vps` uses open-sandbox and files already installed on the SSH host without uploading files.

Android prefers authorized physical devices and can use running emulators. Select among multiple candidates with `--serial`. ADB operates directly on the device. APK installation requires `--run --install`.

```sh
open-sandbox setup --project . --latest
open-sandbox setup --project . --google
open-sandbox auto app/sample.exe
open-sandbox auto app/program --run --output result
open-sandbox auto site/index.html --run --port 8080
open-sandbox auto site/index.html --distro Ubuntu-F
open-sandbox auto prototype:elf --vps my-host
open-sandbox auto prototype:web --vps my-host
open-sandbox auto android:org.example.app
open-sandbox auto sample.apk --serial emulator-5554
```

### Android phones, tablets and TVs

If the build does not identify a phone or tablet, the CLI uses the smallest screen width reported by Android. It treats 600 dp or more as a tablet layout. TV features take precedence. This estimate can change on foldable devices.

Use an authorized ADB device. The hypothetical commands below inspect a device and preview a launch. Replace `SERIAL` and the package name. Add `--run` to launch. The CLI estimates `formFactor` from Android features and build characteristics. TV targets use `LEANBACK_LAUNCHER`. Phones and tablets use `LAUNCHER`, as do unknown devices. A missing or ambiguous activity stops the launch. ADB acts directly on the device without additional isolation.

```sh
open-sandbox diagnose android --serial SERIAL
open-sandbox auto android:org.example.app --serial SERIAL
```

On Windows, `./scripts/test-android.ps1 -Serial SERIAL` runs temporary native tests on ARM64 devices with Android API 24 or later. These tests do not verify app isolation, touch layouts or remote navigation.

On a Windows PC, Linux apps and static sites default to local WSL2. Ubuntu-F is preferred when present. If prerequisites are missing, other WSL2 distributions are checked before launch. Use `--distro Ubuntu-F` to pin the selection. WSL2 failures never trigger an automatic transfer to a VPS.

VPS execution requires explicit selection. Use `prototype:elf` or `prototype:web` for minimal smoke tests. Each creates only a fixed fixture in temporary storage and limits the test to five seconds. No project is uploaded.

### Optional VPS package

Build with `python scripts/build_vps.py`. Verify `dist/open-sandbox-vps.tar.gz.sha256` alongside the archive, then extract the archive under a trusted installation prefix. Keep its bin and lib directories together. The remote SSH command must resolve the packaged open-sandbox executable. Run `open-sandbox vps` on the host to inspect capacity. The controller requires root for system units. Jobs use a temporary unprivileged identity. No daemon is installed.

The tested environment uses systemd 257, cgroup v2, Python 3.10+, bubblewrap and prlimit. Only one job runs at a time. Limits are 128 MiB RAM, no swap, half a CPU, 16 tasks and 60 seconds for the unit. Temporary output is discarded. The 256 MiB tmpfs ceiling shares the RAM budget. Exit 75 indicates a busy host or deferred admission. Use local WSL2 in that case.

## Install and run

```powershell
py -3 -m pip install .
open-sandbox host --human
open-sandbox plugin-install --manifest plugin.json
open-sandbox session-create --name app-work --workspace C:\work\app
open-sandbox session-run --id SESSION_ID --plugin example
open-sandbox session-list
open-sandbox session-stop --id SESSION_ID
```

Plugin manifests contain a name, executable command array, and optional network permission. Windows currently accepts self-contained executables located inside the selected workspace. Linux requires bubblewrap and prlimit. Network access requires both session permission and manifest permission.

## Isolation boundaries

The Windows backend stages workspace files, grants an AppContainer read/execute access to the temporary copy, and copies output from a separate writable temporary directory. Job Objects bound memory and child process count. The parent enforces wall-clock timeout. This is process isolation, not a Windows Sandbox VM.

Linux runs plugins with bubblewrap namespaces, read-only workspace access, a separate writable output directory, and prlimit resource limits. Execution fails closed when the required backend is missing.

Session management currently groups sequential runs and tracks active/stopped state. It does not keep interactive plugin processes alive.

## Tests

```powershell
py -3 -m unittest discover -s windows/tests -v
```

The AppContainer process launch needs additional verification on ordinary Windows Home and Pro systems.

## Languages and search

The [localized site](site/) contains English, Japanese, and 25 additional languages. It links each translation with reciprocal `hreflang` annotations and provides a sitemap. These signals help discovery, but Google does not guarantee crawling, indexing, or ranking.

See [Japanese README](README.japan.md), [development environment](DEVELOPMENT.md), [project design](DESIGN.md), and [Google localized-page guidance](https://developers.google.com/search/docs/specialty/international/localized-versions).




