# 再開 / Resume
- 日本語: `aon-co-jp/open-gtr` を新しく clone して README を読む。次は、GPU のある PC に codex・mistralrs・mold・goose を入れて各命令を実際に試すこと。`cargo test` で試験。
- English: clone `aon-co-jp/open-gtr`, read README. Next: install codex, mistralrs, mold and goose on a GPU PC and try every command for real. Test with `cargo test`.

## 2026-12-30 check / fix
- 日本語: `gtr check`(ビルドと試験)と `gtr fix --run-ok`(Codex が直した後にもう一度試験)を追加(`src/check.rs`)。単体試験10件成功。実物の Codex では未確認。次: 実物の Codex とローカルモデルで `gtr fix` を試す、Windows で確認。再開: 「open-gtr の続き。PORTING.md の末尾を読んで」
- English: added `gtr check` and `gtr fix --run-ok`, which re-runs the tests after each Codex repair (`src/check.rs`). 10 unit tests pass. Not tried with the real Codex. Next: try `gtr fix` with Codex and a local model, and check on Windows. Resume: "continue open-gtr, read the end of PORTING.md".

## 2026-12-30 連携 / integration
- 日本語: RFold(`fit`・`optimize`)、candle(任意 `gtr bench`)、`gtr plan`(open-cpu で測定→RFold で形式選択)、`gtr fix --search`(aruaru-search)を追加。aruaru-search を起動した状態と実物の Codex では未確認、Windows も未確認。再開: 「open-gtr の続き。PORTING.md の末尾を読んで」
- English: added RFold (`fit`, `optimize`), optional candle (`gtr bench`), `gtr plan` (open-cpu measures, RFold chooses) and `gtr fix --search` (aruaru-search). Not tried with a running aruaru-search, the real Codex, or on Windows. Resume: "continue open-gtr, read the end of PORTING.md".

## 2026-12-31 連携と配布 / tools and packages
- 日本語: `gtr tools`・`gtr diag`(open-diag・x3mem・open-cuda を見つけて実行、aruaru-search の起動を確認)、PWA、Android/TV 用 apk、Windows/Linux/macOS のインストーラー(GitHub Actions)を追加。open-directx は呼び出せる機能がまだ無い。実機での確認は未実施。再開: 「open-gtr の続き。PORTING.md の末尾を読んで」
- English: added `gtr tools` / `gtr diag` (finds and runs open-diag, x3mem, open-cuda; checks aruaru-search), a PWA, an Android/TV apk and Windows/Linux/macOS installers built by GitHub Actions. open-directx has nothing to call yet. Not tried on real devices. Resume: "continue open-gtr, read the end of PORTING.md".

## 2026-12-31 静止画とファイル変換 / images and conversion
- 日本語: 静止画生成(ローカルAIのCG、または Stable Diffusion WebUI。PNG/JPG 選択)と、`gtr convert`・画面の「ファイル変換」(文書・Web→PDF、PDF→画像・docx・xlsx・html、用紙と dpi)を追加。LibreOffice・Ghostscript・Chrome/Edge が必要。Linux で確認、Windows・実物の Ollama と SD では未確認。
- English: added still images (CG by a local model or Stable Diffusion WebUI, PNG/JPG) and `gtr convert` plus a web form (office/web to PDF, PDF to image/docx/xlsx/html, paper and dpi). Needs LibreOffice, Ghostscript and Chrome/Edge. Checked on Linux; not on Windows or with real Ollama/SD.
- 2026-12-31 追記: FFmpeg で画像・音声・動画の相互変換を追加(Linux で確認)。脳の CG はシワを増やして半透明にした。 / Added image, audio and video conversion with FFmpeg (checked on Linux). The brain has more folds and is translucent.
- 2026-12-31 追記: ログインした本人は、スマホ・タブレットからも自分の PC で変換できる(Tailscale serve + メールのワンタイムパスワード。Web アドレスの変換は PC 上だけ)。Tailscale と実機では未確認。 / A logged in owner can now convert from a phone or tablet on their own PC (Tailscale serve plus mailed one time password; web addresses only on the PC). Not tried with Tailscale or a real phone.
- 2026-12-31 追記: 画面の「作る」で Web・スマホアプリ・ドライバー・組み込み・OS のコードと、オーディオ回路の図(SVG/PNG)をローカル AI に下書きさせる。模擬の応答でのみ確認、実物のモデルとビルドは未確認。脳の CG は点の数を減らし、時間基準の回転にした。 / The Make section drafts web, phone app, driver, embedded and OS code and audio circuit diagrams (SVG/PNG) with a local model. Checked with a mocked reply only. The brain uses fewer vertices and turns by the clock.
- 2026-12-31 追記: 「作る」欄に添付・貼り付け・URL 読み込みと、図の JPG/PDF 保存を追加。ローカル版は /create。 / The Make section takes attachments, pasted text and URLs, and saves drawings as JPG/PDF too; at /create in the local app.
- 2026-12-31 追記: VS Code 拡張(vscode/)。複数の作業フォルダ・ファイルをマウスか入力で指定し、ローカル Ollama で作成、確認して書き込む。秘密らしいファイルは読み書きしない。実物の VS Code では未確認。 / VS Code extension: several folders and files (pick or type), local Ollama, asks before writing, skips likely secrets. Not tried in a real VS Code.
- 2026-12-31 追記: VS Code 拡張(vscode/、複数フォルダー・ファイル、色で範囲指定、Ollama)と、画面のチャットのフォルダー添付を追加。拡張は VS Code 上では未確認。 / Added a VS Code extension (vscode/) and folder attach in the web chat. The extension has not been run inside VS Code.
- 2026-12-31 追記: open-sandbox(sandbox/、PC の open-sandbox から取り込み)を同梱し、安全な作業の説明を追加。試験36件は Linux で成功。Windows の隔離は未検証。 / Bundled open-sandbox (sandbox/) with a note on working safely. 36 tests pass on Linux; Windows isolation is unverified.
- 2026-12-31 追記: 脳の下に音声再生(男女の声、エコー、BGM、STOP まで繰り返し、声と BGM の音量は別)を追加。声は Open JTalk の NIT ATR503 M001(CC BY 3.0)を加工。実機の音は未確認。 / Added looping voice (two voices, echo) and music below the brain with separate volumes. Voice made with Open JTalk, NIT ATR503 M001 (CC BY 3.0). Not heard on a real device.
- 2026-12-31 追記: YouTube の BGM(分類ボタン・検索・URL・音量・本編へ移動、再生中は隅に追従)を追加。サイト内の検索再生は利用者の API キーが必要。実物の YouTube では未確認。 / Added YouTube background music. Search autoplay needs the user's own API key. Not tried against real YouTube.
- 2026-12-31 追記: 半導体回路の設計(Ollama、言語選択、資料添付)と形式を選ぶダウンロード(.gds .oas .lef .def .v .sv .vhd .sch .sp .cir .net .edif .pdf .png .jpg など)を追加。模擬モデルで確認、実モデルと EDA ツールでは未確認。 / Added semiconductor circuit design with a download format picker. Checked with a mocked model only.
- 2026-12-31 追記: 添付欄に複数ファイル・複数フォルダーの追加、一覧と削除、ZIP保存を追加。変換は複数まとめて ZIP、回路の形式も複数まとめて ZIP。 / Attach fields take several files and folders and can save them as ZIP; batch convert and multi-format circuit export download as ZIP.
  - 保存は一覧で選び、ZIP・1つずつ・フォルダーのまま(対応ブラウザ)から選択。チャットの複数コードもファイルとして保存。 / Pick from a list and save as ZIP, one by one, or keep folders; chat code blocks save as files.
- 2026-12-31 追記: 祝詞の声に独自の「高く澄んだ浮遊感」を追加(誰の声も真似ない加工)。 / Added an original airy chant voice (imitates no one).
- 2026-12-31 追記: /cad(乗り物の形と三面図。STEP/DXF/STL/OBJ/SVG/PDF/PNG/JPG)と /crash(簡易な衝突CG)を追加。コンセプトモデルで製造・安全評価には使えない。 / Added vehicle concept CAD at /cad and a simple crash animation at /crash.
- 2026-12-31 追記: /cad に電車・懸垂式モノレール・リニア・二階建て・耐震/制振ビル、.k/.inp/.nas(形状メッシュのみ)、日英の参考検索(GitHub 自動、Google はリンクまたはローカルアプリ)を追加。 / Trains, monorail, maglev, double deck, seismic buildings, crash mesh files and JA/EN reference search.
- 2026-12-31 追記: /safety(耐震・衝突落下の目安、排気系とマフラーの自動設計)と、生成時の日英検索(GitHubは自動、Googleはリンクか PC アプリ経由)。 / Added /safety and JA/EN reference search on generation.
- 2026-12-31 追記: ロータリーエンジン(図面と排気系)、ハイオク、ディーゼルハイブリッドを追加。 / Added rotary engine (CAD and exhaust), premium petrol and diesel hybrid.
- 2026-12-31 追記: 車両CADに気筒数・排気量・燃料・2WD/4WD・8輪・トラック/バス・2台連結・自動運転センサー配置を追加。 / Vehicle CAD: cylinders, displacement, fuel, drive, eight wheels, trucks and buses, coupled units, automated driving sensor layout.
- 2026-12-31 追記: ドア(なし・1〜6・前開き・スライド・ガルウィング)を指定可能に。 / Door options added.
- 2026-12-31 追記: 上下層連結の制振ビル(積層ゴム・オイルダンパー・ストッパー・風揺れ固定ジャッキ、同調の目安値)を CAD に追加。 / Added an upper-lower coupled damping tower with rough tuning values.
- 2026-12-31 追記: 祝詞ミックスの初音ミク動画の下に Facebook リールを追加。 / Added a Facebook reel under the Miku video.

## maid-cafe.tokyo の知識の呼び出し(2027-01-01)
`open_gtr.Gtr/MaidInfo`(公開の案内ページはログイン不要・同時4件まで。手元の serve はログイン後)と `aruaru_llm.Llm/MaidInfo`(手元)。`{"lang":"fr"}` で国の首都・観光名所・名物、`{"query":"maid"}` で接客の知識。毎回 maid-cafe.tokyo を読み、保存しない。公開先への配備は未実施。

## mistral.rs の自動選択と導入(2027-01-01)
`gtr mistral plan|install|serve [--target vps|pc|phone] [--download-ok] [--noncommercial-ok]`(`src/mistral.rs`)。端末のメモリーから Qwen2.5 の大きさを選び、公式リリース v0.9.5 を SHA-256 照合して取得し、日本語の質問に正しく速く答えた最大のものを採用する。VPS は 1.5B に固定(仮想メモリーも使う)、スマホは実メモリーの半分、PC は7割まで。3B は研究用ライセンスなので `--noncommercial-ok` のときだけ。待ち受けは 127.0.0.1 のみ、常駐登録はしない。Android は専用版が無く、Termux の proot-distro(Ubuntu)内で動かす想定(未確認)。Windows 版の実機も未確認。

## Gemini・Sonnet と別タブのチャット(2027-01-02)
本人(GTR_OWNER_EMAILS)だけが公開チャットで Gemini(GEMINI_API_KEY)と Sonnet を選べる。サイトはチャットを別タブ(?panel=1)で開く。`tools/coder.py` はローカル LLM の Rust 作成→コンパイル→テスト→直しの試験。再開: 「作業フォルダ f:\sandbox 再開して」。
