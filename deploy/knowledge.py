#!/usr/bin/env python3
"""Collect public text of our own sites for the router's quoting answers."""
import json, os, re, urllib.parse, urllib.request, urllib.robotparser
from html.parser import HTMLParser

SITES = ["https://maid-cafe.tokyo/", "https://realdara.pro/"]
OUT = "/var/lib/gtr-knowledge/knowledge.jsonl"
AGENT = "gtr-knowledge/1"
SKIP = re.compile(r"vault|admin|login|\.(zip|exe|msi|apk|png|jpe?g|gif|mp3|mp4|pdf)$", re.I)


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.text, self.links, self.hidden = [], [], 0

    def handle_starttag(self, tag, attrs):
        if tag in ("script", "style", "noscript"):
            self.hidden += 1
        if tag == "a" and dict(attrs).get("href"):
            self.links.append(dict(attrs)["href"])

    def handle_endtag(self, tag):
        if tag in ("script", "style", "noscript") and self.hidden:
            self.hidden -= 1

    def handle_data(self, data):
        if not self.hidden and data.strip():
            self.text.append(" ".join(data.split()))


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": AGENT})
    with urllib.request.urlopen(req, timeout=20) as r:
        kind = r.headers.get_content_type()
        charset = r.headers.get_content_charset() or "utf-8"
        return r.geturl(), kind, r.read(2_000_000).decode(charset, "replace")


def crawl(start, limit=30):
    host = urllib.parse.urlsplit(start).netloc
    robots = urllib.robotparser.RobotFileParser()
    try:
        robots.parse(get(urllib.parse.urljoin(start, "/robots.txt"))[2].splitlines())
    except urllib.error.HTTPError as e:
        if e.code >= 500:
            raise
        robots.parse([])
    queue, seen, rows = [start], set(), []
    while queue and len(seen) < limit:
        url = queue.pop(0)
        if url in seen or not robots.can_fetch(AGENT, url):
            continue
        seen.add(url)
        try:
            final, kind, body = get(url)
        except Exception as e:
            print("skip", url, e)
            continue
        if kind != "text/html" or urllib.parse.urlsplit(final).netloc != host:
            continue
        page = Page()
        page.feed(body)
        chunk = ""
        for line in page.text + [None]:
            if line is not None and len(chunk) + len(line) < 250:
                chunk = f"{chunk} {line}".strip()
                continue
            if len(chunk) > 20:
                rows.append({"url": final, "text": chunk})
            chunk = (line or "")[:250]
        for href in page.links:
            link = urllib.parse.urljoin(final, href).split("#")[0].split("?")[0]
            if urllib.parse.urlsplit(link).netloc == host and link.startswith("https://") and not SKIP.search(link):
                queue.append(link)
    return rows


def main():
    old = []
    if os.path.exists(OUT):
        with open(OUT, encoding="utf-8") as f:
            old = [json.loads(line) for line in f]
    rows = []
    for site in SITES:
        try:
            new = crawl(site)
        except Exception as e:
            print("failed", site, e)
            new = []
        print(site, "passages:", len(new))
        rows += new or [r for r in old if r["url"].startswith(site)]
    with open(OUT + ".tmp", "w", encoding="utf-8") as f:
        f.writelines(json.dumps(r, ensure_ascii=False) + "\n" for r in rows[:3000])
    os.chmod(OUT + ".tmp", 0o644)
    os.replace(OUT + ".tmp", OUT)


if __name__ == "__main__":
    main()
