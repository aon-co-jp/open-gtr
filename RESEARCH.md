# 調査の要約(2026-12-31)
| 取り込む考え方 | 状態 | 出典 |
|---|---|---|
| キーワード検索(BM25)と意味検索の順位融合 | 実装済み(Rerank の hybrid=true、知識検索は BM25)。本番は未反映 | https://1337skills.com/ja/blog/2026-06-12-production-rag-2026-hybrid-search-reranking-graphrag/ |
| 回答の引用を文法で強制 | 未実装 | https://qiita.com/yam_dev/items/cd813dfd8f73b3951211 |
| MCP、必要時だけ読むスキル、文脈の圧縮 | 未実装 | https://openalternative.co/alternatives/claude-code |
| 推論エンジン mistral.rs(純 Rust)の併用 | 未検討 | https://github.com/EricLBuehler/mistral.rs |
| 小型モデル(LFM は年商1000万ドル以上の企業は別契約) | PC 向け。未導入 | https://docs.liquid.ai/lfm/help/model-license |
