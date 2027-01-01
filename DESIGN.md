# 共用AIの設計(2026-12-31)

## 構成
- AIは **VPSで1プロセスだけ** 動かし、各サイト・各アプリはそこを呼ぶ(忍者分身の術、非同期マルチスレッド)。
- 中身は `eco-llm/`。aruaru-llm(コミット 74b59d5)のコードをそのままコピーした Rust + RPoem。
  機能名(`/aruaru_llm.Llm/*`)は変えないので、呼び出し側は接続先を変えるだけでよい。
- 依存: 隣に `RPoem`・`open-cuda`・`open-cpu`・`RStd`・`RJSON` のリポジトリが必要(`eco-llm/Cargo.toml`)。

## VPSの制約(2026-12-31 実測)
メモリー1.7GB(空き約325MB)、スワップ使用3.3GB、CPU 3、ディスク空き23GB。
2つ目のAIは増やさず、今の `aruaru-llm.service` と **入れ替える**。大きなLLMはVPSでは動かさない。

## 切り替え手順
1. パソコンでビルドする(VPSではビルドしない)。テストする。
2. 今の実行ファイルを控え、別ポートで新しい方を起動して主な機能を比べる。
3. 問題がなければ入れ替える。失敗したら控えに戻す。
4. `easy-web.tokyo/open-gtr.com` の経路を足し、各呼び出し元を順に切り替える。
5. 全部の動作を確認し、本人に再確認してから aruaru-llm を削除する。

## 完了の条件
ビルドと全テストが成功 / 旧と同じ応答 / 全呼び出し元が接続成功 / 戻し方を確認済み。

## 追加の方針(2026-12-31): 適材適所
新しく作らず、RPoem にある部品を使う。土台は hyper + tokio(`open-runo-poem-compat` がその形)。

| 要件 | 使うもの | 現状 |
|---|---|---|
| VersionLessAPI | `open-runo-versionless-api`(名前変更・既定値・非推奨) | 部品あり。`eco-llm/` には未接続 |
| 呼び出し方式 | Connect(POST + JSON)、`open-runo-connect-*` | `eco-llm/` は Connect 形式。部品への置き換えは未実施 |
| Cosmo有料版の互換 | `open-runo-scim`(SCIM 2.0)、`open-runo-federation` | 部品あり(federation は簡易版)。SSO は `open-runo-sso`(2026-12-31 新規、通信と画面は未接続) |
| Tauri互換 | `open-runo-openapi` の invoke 定義・TypeScript クライアント出力 | 未接続 |
| WASM | ブラウザー側の軽い処理だけ(入力の検査、画像の前処理など) | 未実装。AIの推論はサーバーか利用者のPC |

### 順番
1. 移植した中身を旧版と同じ動きで入れ替える(機能は変えない)
2. VersionLessAPI を接続(欄は足すだけ、古い呼び出しを壊さない)
3. Tauri 向けの定義を出力し、デスクトップ版で使う
4. SCIM → SSO。利用者が1人の間は急がず、公開窓口は認証なしで開けない
5. WASM は効果を計ってから入れる
