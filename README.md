# open-gtr

## 日本語
ローカルPCで使う、コーディングAIと画像・動画・3D・音声の道具を `gtr` という1つの命令にまとめた Rust 製の起動ツールです。中身は各オープンソースで、このリポジトリには同梱しません(利用者が別に入れます)。

| 機能 | 使うもの | ライセンス |
|---|---|---|
| コーディングAI | [openai/codex](https://github.com/openai/codex) | Apache-2.0 |
| ローカルLLM・読み上げ・文字起こし | [mistral.rs](https://github.com/EricLBuehler/mistral.rs) | MIT |
| 画像・動画・3D生成 | [mold](https://github.com/utensils/mold) | MIT |
| コーディングAI(2つ目) | [goose](https://github.com/aaif-goose/goose) | Apache-2.0 |
| Web画面 | [Poem](https://github.com/poem-web/poem) | MIT / Apache-2.0 |
| 2D画像処理(AIなし) | [image](https://github.com/image-rs/image) クレート | MIT / Apache-2.0 |

使い方は `gtr help`、入っている道具の確認は `gtr doctor`。

## 自動DEBUG・脆弱性修正・Web画面
- `gtr debug`: Codex がビルドと試験を行い、失敗の原因を直します。
- `gtr check`: そのフォルダーのビルドと試験を実行します(Rust・npm・Python・Go。AIは使いません)。
- `gtr fix --run-ok [回数]`: 試験して、失敗したら Codex に直させ、**もう一度試験して**確かめます(既定3回、最大10回)。試験はサンドボックスの外で動き、Codex が書き換えたコードも実行されるので、自分のプロジェクトでだけ使ってください。
- `gtr audit`: 依存ライブラリとコードの脆弱性を調べて直します。
- どちらも作業フォルダーの中だけ書き換えられる設定(`workspace-write`)で動きます。結果は `git diff` で確認してから使ってください。
- `gtr web`: http://127.0.0.1:8199 に画面を開きます。画像・動画・3D・音声だけを実行でき、ファイルは起動したフォルダー内に限ります。このPC内専用で、ログインはありません。
- `gtr goose`: goose をそのまま呼びます。モデルの設定は goose 側で行います。

## 構成
本体は Rust のネイティブ実装です。`npm/` は配布の入口、`sdk/typescript/` は `gtr web` を呼ぶ TypeScript SDK です。npm には公開していません(CI が `.tgz` を作ります)。コマンドの隔離(サンドボックス)は Codex の機能を使っていて、gtr 独自の隔離はありません。

**正直な注意**
- 有料版の Codex や Claude と同じ性能にはなりません。性能は選ぶモデルと PC の GPU で決まります。
- 画像・動画・3D生成は、事実上、性能の高い GPU が必要です。
- モデルは数GB以上になることがあり、ライセンスはモデルごとに違います(地域や商用利用の制限があるものもあります)。そのためダウンロードが起きる命令には `--download-ok` が要ります。
- 確認済みなのは、ビルド、単体試験10件(`gtr fix` の繰り返しは偽の Codex で確認)、`gtr check`、`gtr edit` の縮小、`gtr doctor`、Web画面の応答(curl)だけです。`gtr debug`・`gtr audit`・`gtr goose` も実物では未確認です。AIを使う命令は、実際の道具とモデルではまだ試していません。

## English
`gtr` is a small Rust launcher that puts a local coding agent and image, video, 3D and speech tools behind one command. The engines are the projects listed above; they are not bundled, you install them yourself.

**Limits**
- It will not match the paid Codex or Claude services. Quality depends on the model and your GPU.
- Image, video and 3D generation practically need a strong GPU.
- Models can be several GB and each has its own license (some restrict regions or commercial use), so commands that may download require `--download-ok`.
- Only the build, 10 unit tests (the `gtr fix` loop with a fake Codex), `gtr check`, `gtr edit` resize, `gtr doctor` and the web responses (curl) are verified. The AI commands have not been run against the real tools and models.

## Auto debug, security fixes, web UI
- `gtr check` runs the project's build and tests (Rust, npm, Python, Go; no AI).
- `gtr fix --run-ok [rounds]` checks, lets Codex repair, and checks again (default 3, max 10). The checks run outside the sandbox, including code Codex just changed, so use it only on your own project.
- `gtr debug` / `gtr audit` run Codex in the `workspace-write` sandbox to fix failing builds and tests, or vulnerable code and dependencies. Review with `git diff`.
- `gtr web` serves a Poem UI on 127.0.0.1:8199 for the media commands only, with files limited to the start folder. No login; this PC only.
- `gtr goose` passes through to goose.

## Layout
The core is native Rust. `npm/` is the install wrapper and `sdk/typescript/` calls `gtr web`. Nothing is published to npm (CI builds `.tgz` files). Sandboxing is Codex's; gtr adds none of its own.

## Build
    cargo build --release
