# aruaru-llm からの移植状況(2026-12-31)
- [x] コードを `eco-llm/` にコピー(84機能すべて。コミット 74b59d5)
- [x] コピー先で `cargo check --locked` 成功
- [x] `cargo test`(PC、198件成功・4件対象外)
- [x] パソコンでリリースビルド(a2d9397、F:\sandbox\llm-deploy\aruaru-llm)
- [ ] VPSで旧版と比較して入れ替え
- [ ] easy-web.tokyo/open-gtr.com の設置
- [ ] 呼び出し元の切り替えと接続試験
- [ ] 本人に再確認して aruaru-llm を削除(それまで削除・停止しない)

## 2026-12-31 VPS の入れ替え
- [x] 新しいバイナリー(a2d9397)を別ポートで試し、主な呼び出しの HTTP 状態が同じことを確認して本番(aruaru-llm.service)を入れ替えた。応答の中身の比較はしていない。
- 古いバイナリー: /root/repository/aruaru-llm/target/release/aruaru-llm.prev-20261231185514
- 直後の空きメモリーは約81MB(起動直後の値)。大きいモデルはこの VPS では動かせない。


## 2027-01-01 eco-llm(残りのファイルも移植)
- `llm/` を `eco-llm/` に改名。aruaru-llm(74b59d5)の170ファイル中167を収録。
- 除外: ビルド済みインストーラー2個、`android/local.properties`。
- VPS の systemd 設定を `eco-llm/deploy/vps/` に保存。
- `eco-llm/.github/workflows/` はこの位置では動かない(CI は未移設)。`gtr` への統合も未実施。

## 2027-01-01 eco-llm の省資源化と自動チューニング
- 端末の性能を測り、入る中で一番大きいモデルを日本語テストで選ぶ。毎朝4時(日本時間)に新しい LLM を6言語で調査し、再テストする(`ECO_AUTOTUNE=1`、取得は `ECO_AUTOTUNE_DOWNLOAD=1`)。
- 自動導入は信頼する公開元・Apache-2.0/MIT・qwen2 形式だけ。
- PC 実測(3コア): 0.5B は返答約3秒、1.5B INT8 は毎秒約1.7文字で合格。VPS では未実測。
- Python 版の実験(experiments/pyserver)は中止のため削除。
