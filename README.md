# open-gtr

## 日本語
ローカルPCで使う、コーディングAIと画像・動画・3D・音声の道具を `gtr` という1つの命令にまとめた Rust 製の起動ツールです。中身は各オープンソースで、このリポジトリには同梱しません(利用者が別に入れます)。

| 機能 | 使うもの | ライセンス |
|---|---|---|
| コーディングAI | [openai/codex](https://github.com/openai/codex) | Apache-2.0 |
| ローカルLLM・読み上げ・文字起こし | [mistral.rs](https://github.com/EricLBuehler/mistral.rs) | MIT |
| 画像・動画・3D生成 | [mold](https://github.com/utensils/mold) | MIT |
| 2D画像処理(AIなし) | [image](https://github.com/image-rs/image) クレート | MIT / Apache-2.0 |

使い方は `gtr help`、入っている道具の確認は `gtr doctor`。

**正直な注意**
- 有料版の Codex や Claude と同じ性能にはなりません。性能は選ぶモデルと PC の GPU で決まります。
- 画像・動画・3D生成は、事実上、性能の高い GPU が必要です。
- モデルは数GB以上になることがあり、ライセンスはモデルごとに違います(地域や商用利用の制限があるものもあります)。そのためダウンロードが起きる命令には `--download-ok` が要ります。
- 確認済みなのは、ビルド、単体試験4件、`gtr edit` の縮小、`gtr doctor` だけです。AIを使う命令は、実際の道具とモデルではまだ試していません。

## English
`gtr` is a small Rust launcher that puts a local coding agent and image, video, 3D and speech tools behind one command. The engines are the projects listed above; they are not bundled, you install them yourself.

**Limits**
- It will not match the paid Codex or Claude services. Quality depends on the model and your GPU.
- Image, video and 3D generation practically need a strong GPU.
- Models can be several GB and each has its own license (some restrict regions or commercial use), so commands that may download require `--download-ok`.
- Only the build, 4 unit tests, `gtr edit` resize and `gtr doctor` are verified. The AI commands have not been run against the real tools and models.

## Build
    cargo build --release
