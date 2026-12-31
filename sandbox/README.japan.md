# open-sandbox

**open-sandbox** は、仮想化診断、ワークスペース履歴、プラグイン登録、隔離実行を扱う実験段階のローカル CLI です。Linux では bubblewrap と prlimit を使います。Windows の AppContainer プロセスバックエンドは実験段階で、実行検証を通過していません。

## 主な開発スタック

次の実装段階では、プラグインとセッションの制御に、Rust製・C++不使用でMojo互換を目指す言語 **RMojo** を使います。現在実装済みの構文は部分対応です。FastAPI互換のRust製アプリケーション層 **RFastAPI** も単体開発します。**RFaRea** は、RFastAPI と Reaxt の必要な全機能を内包し、両プロジェクトのインストールやリンクなしで動く単体製品を目指します。現在のセッションパネルは最初の一部であり、機能同等性は未達です。OS のプロセス起動とセキュリティポリシーは小さなネイティブ Rust 層に置きます。CLI とローカル実行基盤は Web リスナーなしでも動作します。ブラウザー/WASM をプロセス隔離境界にはしません。移行中の現行 CLI は Python です。

`pl2pl ir <dir> --format mojo --out <dir>` は対応範囲の定数ルートhandler戻り値を変換し、未対応の動的handlerは501のままにします。別の `pl2pl py2mojo` コマンドは、対応する構文をRMojo付属の部分変換器へ委譲することでローカルCLIのPythonソースにも適用できます。プラグイン名検証の一部はこの経路で移植しましたが、CLI全体は未変換です。[開発環境](DEVELOPMENT.japan.md)と[設計・リリース判定](DESIGN.japan.md)を参照してください。

## Windows の対応状況

Windows Sandbox 自体は Windows Home では利用できません。AppContainer API は別の Windows プロセス隔離 API です。Microsoft は Windows 8 以降のデスクトップクライアント向けに記載しており、Pro 専用のエディション制限を示していません。現在の実装は実験段階です。利用可能な Windows ランナーでは、プロセス生成前に `CreateAppContainerProfile` が `0x80070002` を返しました。通常ユーザーの Windows Home ではトークン、入力の読み取りと書き込み拒否、出力への書き込みを確認しました。通信制限は未検証です。[設計書](DESIGN.japan.md)の実行判定を通過するまでは、未信頼コード向けのセキュリティ境界としてこのリリースを使わないでください。

## 環境診断と実行先の選択

起動時に Python 候補を検査します。明示する場合は `OPEN_SANDBOX_PYTHON` に実行ファイルのパスを指定します。`setup` は WSL、ADB、Rust、Node.js と一部のフレームワークを診断します。`--latest` は公式 Git タグのうち数値3部の最大値を毎回取得します。`--google` はさらに検出技術ごとに公式サイトに限定した Google 検索をブラウザーで開きます。タグは更新候補です。依存関係や権限は変更しません。

`auto` は実行先を表示し、`--run` で実行します。Windows の自己完結型 EXE は AppContainer、Linux ELF と静的サイトは Linux または WSL2 の bubblewrap を使います。アプリやサイトは専用フォルダーに置いてください。静的サイトはそのフォルダー全体をループバックで一時公開します。URL 指定は curl による取得のみです。`--vps` は SSH 先に導入済みの open-sandbox と配置済みのファイルを使い、ファイル転送は行いません。

Android は承認済み実機を優先し、起動済みエミュレーターも使えます。候補が複数ある場合は `--serial` で選びます。ADB は実機を直接操作します。APK の導入には `--run --install` が必要です。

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

### Android スマホ・タブレット・TV

ビルド属性でスマホとタブレットを区別できない場合は、Android が報告する最小画面幅を使い、600 dp 以上をタブレット相当と判定します。TV の機能情報を優先します。折りたたみ端末などでは判定が変わることがあります。

ADB で承認した端末を使います。以下は診断と起動計画を確認する仮の例です。`SERIAL` とパッケージ名を置き換え、起動時には `--run` を加えます。CLI は端末機能とビルド属性から `formFactor` を推定します。TV では `LEANBACK_LAUNCHER`、スマホ・タブレット・種別不明の端末では `LAUNCHER` を使います。起動先が一意に決まらない場合は停止します。ADB は追加の隔離なしで端末を直接操作します。

```sh
open-sandbox diagnose android --serial SERIAL
open-sandbox auto android:org.example.app --serial SERIAL
```

Windows では `./scripts/test-android.ps1 -Serial SERIAL` で Android API 24 以上の ARM64 端末に一時的なネイティブテストを転送して実行します。アプリの隔離、タッチ画面のレイアウト、リモコン操作は検証対象外です。

Windows PC で Linux アプリや静的サイトを試す場合は、ローカルの WSL2 を使います。Ubuntu-F があれば優先し、必要なツールが不足している場合は起動前に別の WSL2 環境を確認します。`--distro Ubuntu-F` を指定すると対象を固定できます。WSL2 の失敗時に VPS へ自動転送しません。

VPS は明示指定時だけ使います。最小試験には `prototype:elf` または `prototype:web` を指定します。実行時に一時領域内で固定の試験ファイルだけを用意し、最長5秒で試験を終了します。プロジェクトは転送しません。

### オプションの VPS 版

`python scripts/build_vps.py` で作成します。アーカイブと同じ場所に置いた `dist/open-sandbox-vps.tar.gz.sha256` で照合し、管理者が管理する場所に展開します。bin と lib の相対配置を維持し、SSH から配布版の open-sandbox を呼び出せるようにします。ホストで `open-sandbox vps` を実行すると余力を確認できます。システムユニットを起動する制御側には root 権限が必要です。ジョブは一時的な非特権ユーザーで動作し、常駐サービスは設置しません。

検証環境は systemd 257、cgroup v2、Python 3.10 以上、bubblewrap、prlimit です。同時実行は1件、メモリ128 MiB、スワップなし、CPU 0.5個分、16タスク、ユニットの実行時間60秒が上限です。一時出力は終了時に破棄します。tmpfs は上限256 MiB ですが、メモリ枠を共有します。終了コード75は実行中のジョブがあるか受付保留を示します。その場合はローカル WSL2 を使用してください。

## インストールと実行

```powershell
py -3 -m pip install .
open-sandbox host --human
open-sandbox plugin-install --manifest plugin.json
open-sandbox session-create --name app-work --workspace C:\work\app
open-sandbox session-run --id SESSION_ID --plugin example
open-sandbox session-list
open-sandbox session-stop --id SESSION_ID
```

プラグイン manifest は名前、実行コマンド配列、任意のネットワーク権限を指定します。現在の Windows 実装は選択したワークスペース内にある自己完結型実行ファイルを受け付けます。Linux では bubblewrap と prlimit が必要です。ネットワーク接続にはセッションと manifest の両方で許可が必要です。

## 隔離の境界

Windows バックエンドはワークスペースを一時領域へステージし、AppContainer にそのコピーへの読み取り・実行権限を与え、別の一時出力先から結果をコピーします。Job Object でメモリと子プロセス数を制限し、親プロセスで実行時間を制限します。これはプロセス隔離であり、Windows Sandbox VM ではありません。

Linux では bubblewrap の名前空間、読み取り専用ワークスペース、別の書き込み可能な出力先、prlimit によるリソース制限を使います。必要なバックエンドがない場合は実行を拒否します。

セッション管理は現在、逐次実行をまとめて active/stopped 状態を記録します。対話型プラグインプロセスを常駐させる機能はありません。

## テスト

```powershell
py -3 -m unittest discover -s windows/tests -v
```

AppContainer のプロセス起動には、通常の Windows Home と Pro で追加検証が必要です。

## 言語と検索

[多言語サイト](site/)には英語、日本語、追加25言語のページがあります。各ページは相互 `hreflang` とサイトマップを備えています。これらは発見を助けますが、Google のクロール、インデックス登録、順位を保証しません。

[英語版 README](README.md)、[開発環境](DEVELOPMENT.japan.md)、[設計書](DESIGN.japan.md)、[Google の多言語ページ案内](https://developers.google.com/search/docs/specialty/international/localized-versions)も参照してください。




