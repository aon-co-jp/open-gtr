#!/usr/bin/env python3
"""Export headlines from the maid-cafe.tokyo news stock for quoting and search (run as root)."""
import json, os, sqlite3

DB = "/root/url/easy-web.tokyo/maid-cafe.tokyo/english/data/news-stock.sqlite3"
OUT = "/var/lib/gtr-knowledge/news.jsonl"

db = sqlite3.connect(f"file:{DB}?mode=ro", uri=True, timeout=30)
rows = db.execute("SELECT url, title, source, published_at FROM news_items ORDER BY published_at DESC LIMIT 5000")
with open(OUT + ".tmp", "w", encoding="utf-8") as f:
    for url, title, source, at in rows:
        if url.startswith(("http://", "https://")):
            item = {"url": url, "text": f"{title}({source})", "at": at}
            f.write(json.dumps(item, ensure_ascii=False) + "\n")
os.chmod(OUT + ".tmp", 0o644)
os.replace(OUT + ".tmp", OUT)
