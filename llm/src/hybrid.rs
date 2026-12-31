//! キーワード検索(BM25)と、順位の融合(RRF)。外部の依存なし。
use std::collections::{HashMap, HashSet};

use crate::knowledge::terms;

/// 各文書の BM25 点(一致する語がなければ 0)。
pub(crate) fn bm25(query: &str, docs: &[&str]) -> Vec<f32> {
    const K1: f32 = 1.2;
    const B: f32 = 0.75;
    let q: HashSet<String> = terms(query).into_iter().collect();
    let tf: Vec<(HashMap<String, f32>, f32)> = docs
        .iter()
        .map(|d| {
            let t = terms(d);
            let len = t.len() as f32;
            let mut m = HashMap::new();
            for w in t {
                *m.entry(w).or_insert(0.0) += 1.0;
            }
            (m, len)
        })
        .collect();
    let n = docs.len() as f32;
    let avg = (tf.iter().map(|d| d.1).sum::<f32>() / n.max(1.0)).max(1.0);
    let mut scores = vec![0.0; docs.len()];
    for w in &q {
        let df = tf.iter().filter(|d| d.0.contains_key(w)).count() as f32;
        let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
        for (s, (m, len)) in scores.iter_mut().zip(&tf) {
            if let Some(f) = m.get(w) {
                *s += idf * f * (K1 + 1.0) / (f + K1 * (1.0 - B + B * len / avg));
            }
        }
    }
    scores
}

/// Reciprocal Rank Fusion。点の尺度が違う複数の結果を順位だけで混ぜる。
/// 点が 0 以下の文書は、その一覧では順位なしとして扱う(`keep_zero`が偽の一覧)。
pub(crate) fn rrf(lists: &[(&[f32], bool)]) -> Vec<f32> {
    let n = lists.first().map_or(0, |l| l.0.len());
    let mut out = vec![0.0; n];
    for (scores, keep_zero) in lists {
        let mut order: Vec<usize> = (0..n).filter(|&i| *keep_zero || scores[i] > 0.0).collect();
        order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
        for (rank, i) in order.into_iter().enumerate() {
            out[i] += 1.0 / (61.0 + rank as f32);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_word_wins_and_japanese_works() {
        let s = bm25("東京の天気", &["東京の天気は晴れ", "大阪の料理", "天気の話"]);
        assert!(s[0] > s[2] && s[2] > s[1]);
        assert_eq!(bm25("rust", &[]), Vec::<f32>::new());
    }

    #[test]
    fn fusion_prefers_documents_high_in_both() {
        let dense = [0.9, 0.8, 0.1];
        let words = [0.0, 3.0, 1.0];
        let f = rrf(&[(&dense, true), (&words, false)]);
        assert!(f[1] > f[2] && f[2] > f[0]);
    }
}
