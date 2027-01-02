# open-gtr

## 調査機能
`gtr research <言語・フレームワーク名> 質問`(laravel fastapi rails spring poem axum tauri flutter reactnative android swift rpoem mfastapi は公式ページも調べます。他の名前は GitHub と Web 検索のみ)、チャットでは `/調査 poem 質問`。
GitHub(公式リポジトリの issue とリポジトリ検索)、aruaru-search の Web 検索、公式サイトの該当段落だけを集めます。
Google の公式検索 API は 2027-01-01 で終了のため使いません。任意: `GTR_GITHUB_TOKEN`(検索回数の上限を上げる)。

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

## プラグイン(Rust)
| 名前 | 命令 | 内容 |
|---|---|---|
| [RFold](https://github.com/aon-co-jp/RFold)(常に同梱) | `gtr fit`・`gtr optimize` | 東芝のシミュレーテッド分岐の考え方と、DeepSeek の MLA・MoE 退避の容量計算 |
| [candle](https://github.com/huggingface/candle)(`--features candle`) | `gtr bench` | CPU の行列計算の速さを測る |

`gtr fit 671 24 256 Q2_K` は容量の見積もりだけで、速度は分かりません。`gtr optimize` は近似解で、最適とは限りません。東芝の SQBM+ や DeepSeek のコードではありません。

## 組み合わせて使う
- `gtr plan 70`: open-spec(open-cpu)がこの PC の CPU と空きメモリーを測り、RFold が 70B のモデルを載せる量子化形式を選びます(容量だけ。速度は分かりません。GPU は NVIDIA だけ測れます)。
- `gtr fix --run-ok --search`: 失敗したら、エラーの1行目(パス・`=`・長い文字列は除く)を、このPCで動く [aruaru-search](https://github.com/aon-co-jp/aruaru-search) で検索し、結果を Codex の参考にします。**検索語は外の検索サービスに送られます。** 結果は信用できない情報として渡すので、直った内容は `git diff` で確認してください。

## 構成
本体は Rust のネイティブ実装です。`npm/` は配布の入口、`sdk/typescript/` は `gtr web` を呼ぶ TypeScript SDK です。npm には公開していません(CI が `.tgz` を作ります)。コマンドの隔離(サンドボックス)は Codex の機能を使っていて、gtr 独自の隔離はありません。

**正直な注意**
- 有料版の Codex や Claude と同じ性能にはなりません。性能は選ぶモデルと PC の GPU で決まります。
- 画像・動画・3D生成は、事実上、性能の高い GPU が必要です。
- モデルは数GB以上になることがあり、ライセンスはモデルごとに違います(地域や商用利用の制限があるものもあります)。そのためダウンロードが起きる命令には `--download-ok` が要ります。
- 確認済みなのは、ビルド、単体試験16件(`gtr fix` の繰り返しは偽の Codex で確認)、`gtr check`、`gtr edit` の縮小、`gtr doctor`、Web画面の応答(curl)だけです。`gtr debug`・`gtr audit`・`gtr goose` も実物では未確認です。AIを使う命令は、実際の道具とモデルではまだ試していません。

## English
`gtr` is a small Rust launcher that puts a local coding agent and image, video, 3D and speech tools behind one command. The engines are the projects listed above; they are not bundled, you install them yourself.

**Limits**
- It will not match the paid Codex or Claude services. Quality depends on the model and your GPU.
- Image, video and 3D generation practically need a strong GPU.
- Models can be several GB and each has its own license (some restrict regions or commercial use), so commands that may download require `--download-ok`.
- Only the build, 16 unit tests (the `gtr fix` loop with a fake Codex), `gtr check`, `gtr edit` resize, `gtr doctor` and the web responses (curl) are verified. The AI commands have not been run against the real tools and models.

## Auto debug, security fixes, web UI
- `gtr check` runs the project's build and tests (Rust, npm, Python, Go; no AI).
- `gtr fix --run-ok [rounds]` checks, lets Codex repair, and checks again (default 3, max 10). The checks run outside the sandbox, including code Codex just changed, so use it only on your own project.
- `gtr debug` / `gtr audit` run Codex in the `workspace-write` sandbox to fix failing builds and tests, or vulnerable code and dependencies. Review with `git diff`.
- `gtr web` serves a Poem UI on 127.0.0.1:8199 for the media commands only, with files limited to the start folder. No login; this PC only.
- `gtr goose` passes through to goose.

## Plugins
RFold is always built in (`gtr fit`, `gtr optimize`: simulated bifurcation and MoE capacity estimates). candle is optional (`--features candle`, `gtr bench`). Neither is Toshiba's SQBM+ or DeepSeek's code; estimates are not speed measurements.

## Working together
- `gtr plan 70`: open-spec (open-cpu) measures CPU and free memory, then RFold picks a format for a 70B model (capacity only; NVIDIA GPUs only).
- `gtr fix --run-ok --search`: the first error line (paths, `=` and long tokens removed) is searched with a local aruaru-search and given to Codex as untrusted notes. **The query leaves this PC**; review with `git diff`.

## Layout
The core is native Rust. `npm/` is the install wrapper and `sdk/typescript/` calls `gtr web`. Nothing is published to npm (CI builds `.tgz` files). Sandboxing is Codex's; gtr adds none of its own.

## Build
    cargo build --release

## チャット・翻訳・検索・ログイン(2026-12-30)
- `gtr web`: 画面でチャット・翻訳・検索・GGUF の UPLOAD。チャットと翻訳は Ollama、検索は aruaru-search(4610番)が必要。
- 公開する場合は `GTR_PUBLIC_HOSTS`(例 `open-gtr.com,www.open-gtr.com`)、`GTR_LOGIN_EMAILS`(ログインできるアドレス)、`GTR_SMTP_URL`、`GTR_MAIL_FROM` を設定。ワンタイムパスワードをメールで送る。
- `gtr api`: 他のプログラム用(`aruaru_llm.Llm/` の GenerateQwen・Chat・Translate・Rerank・Search)。この PC 内専用で、公開しない。
- クラウドのモデル(任意・有料): サーバーに `ANTHROPIC_API_KEY`・`GEMINI_API_KEY`・`DEEPSEEK_API_KEY` を設定したものだけ、画面のチャットと翻訳で選べる(Claude、Gemini、DeepSeek)。1日の上限は合計で `GTR_CLOUD_DAILY_USD`(既定 2 ドル、再起動で 0 に戻る)。入力は選んだ会社へ送られる(DeepSeek は中国の会社)。`gtr api` からは使えない。実際の API 呼び出しは未確認。画面を開いたときに(6時間ごとに)各社のモデル一覧を調べ、同じ系統の新しい版があれば自動でそちらに切り替える(料金は未確認なので、上限の計算では2倍で数える)。`deepseek-flash` は DeepSeek 側が最新版に向ける名前。
- `gtr models`: おすすめのローカル LLM の一覧・導入(`--download-ok`)・GGUF の登録。
- ほかに Runtime・Classify・Ocr(tesseract が必要)・SearchRaw・KnowledgeSearch(`GTR_KNOWLEDGE` の jsonl)・QwenSelect・QwenInstall(`GTR_ALLOW_DOWNLOAD=1` のときだけ)・ChatProvidersCompletePriority。aruaru-llm と同じ 4600 番なので、呼び出し側は aruaru-llm を止めて `gtr api` を起動すれば切り替わる。
- 実際のモデルとメールサーバーでの動作は未確認。

## 配布(2026-12-31)
- 利用者は [Releases](https://github.com/aon-co-jp/open-gtr/releases/latest) からダウンロードし、自分の PC の Ollama で動かす。サーバーで LLM は動かさない。
- 公開サイトは案内ページだけ(`gtr page`)。クラウドのモデル(有料)はコードに残すが、API キーを設定しない限り無効。
- `v*` タグを push すると GitHub Actions が Windows・Linux・macOS(Apple シリコン)版を公開する。

## この PC でできることの予測 / What can my PC do?
画面(`gtr web` と案内ページ)の「この PC でできることの予測」で、VRAM とシステムメモリーを選ぶと表示する。`gtr web` では自動検出もできる。すべて目安で、実測ではない。
Pick VRAM and system RAM in the page (`gtr web` can detect them). Rough estimates, not measurements.

| VRAM | システムメモリー / RAM | 文章 / Text | 画像 / Image | 動画 / Video |
|---|---|---|---|---|
| GPUなし | 8GB+ | 0.8〜4B(遅い) | 非常に遅い | × |
| 2GB | 8GB+ | 0.8B | 実用外 | × |
| 4GB | 8〜16GB | 4B | 遅い | × |
| 6GB | 16GB | 4〜7B | 小さい画像 | ほぼ無理 |
| 8GB | 16GB | 7〜9B | 可能 | 短く低画質 |
| 12〜16GB | 32GB | 14B 前後 | 快適 | 短い動画 |
| 24GB+ | 64GB | 30B 前後 | 快適 | 可能 |

| 内容 / What | システムメモリー / RAM | VRAM |
|---|---|---|
| WEBサイト / Web (HTML, CSS, JavaScript, TypeScript) | 8GB+ | 不要 / none |
| Ruby + Ruby on Rails | 8GB+ | 不要 / none |
| PHP + Laravel | 8GB+ | 不要 / none |
| Python + FastAPI | 8GB+ | 不要 / none |
| Rust + Poem | 8GB+(16GB 推奨 / advised) | 不要 / none |
| スマホ / Mobile (Kotlin, Swift, Flutter, React Native, Tauri) | 16GB+(iOS は Mac / needs a Mac) | 不要 / none |
| 画像処理(変換・サイズ変更)/ Image editing, no AI | 4GB+ | 不要 / none |
| 画像生成 AI / Image AI (mold: SD 1.5, SDXL, FLUX) | 16GB+ | 6GB+(8〜12GB 推奨 / advised) |
| 動画生成 AI / Video AI (mold: LTX-Video) | 32GB+ | 12GB+(24GB 推奨 / advised) |
- 公開の住所は https://open-gtr.com (DNS の A レコードを VPS に向けてから `deploy-gtr.bat` を実行する。証明書は certbot で取る)。まだ公開していない。

## 管理者モードと声の登録
- ロゴ「OpenGTR」の O、続けて G をクリックすると `admin` が開く。管理者のメールに6桁のコードが届く。
- 音声は1つの声につき7本まで(1本20MB)。本人または許可を得た声だけ登録する。
- サーバーの設定: `GTR_SMTP_URL`・`GTR_MAIL_FROM`(メール送信)、`GTR_ADMIN_EMAILS`、`GTR_PUBLIC_HOSTS`、`GTR_VOICE_DIR`。
- 声の合成は `GTR_VOICE_CMD` のプログラム(引数: 声のフォルダー、文章ファイル、出力 WAV)が行う。エンジンは同梱していない。

## 端末を自分専用にする(任意)

コードを直さず、環境変数だけで設定できます。未設定なら、全端末を全員で使います。

| 設定する所 | 環境変数 | 例 |
|---|---|---|
| `gtr router` | `GTR_ROUTER_BACKENDS`(ポート:強さ) | `4601:7,4602:3` |
| `gtr router` | `GTR_ROUTER_OWNER_PORTS`(自分専用のポート) | `4602` |
| `gtr page` | `GTR_OWNER_EMAILS`(本人のアドレス) | `you@example.com` |

自分専用の端末は、本人のアドレスで公開チャットにログインしたときだけ使われます。ルーターは 127.0.0.1 のみで待ち受けるため、外部には公開しないでください。モデルのライセンスは利用者が確認してください。

### 本人だけが Gemini・Sonnet を使う(任意)

`gtr page` に `GTR_OWNER_EMAILS` と `GEMINI_API_KEY`(と必要なら `ANTHROPIC_API_KEY`)を設定すると、本人のログインにだけ AI と LOW・MID・HI の選択が出ます。キーがあれば Gemini を Sonnet より先に(既定で)使います。Gemini の無料枠に入力した内容は Google の製品改善に使われるため、秘密の情報は入れないでください。上限は `GTR_CLOUD_MONTHLY_USD`(既定 10 ドル/月)と `GTR_CLOUD_DAILY_USD`(既定 2 ドル/日)です。再起動後も月の合計を残すには `GTR_CLOUD_SPENT_FILE` に書き込めるファイルを指定します。表示額は目安なので、API の管理画面でも上限を設定してください。
