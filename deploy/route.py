"""Points open-gtr.com at open-gtr in open-web-server's domains.toml."""
import re
import sys

ADDR = "127.0.0.1:8199"
HOST = "open-gtr.com"


def field(block, name):
    m = re.search(rf'^{name}\s*=\s*"([^"]*)"', block, re.M)
    return m.group(1) if m else None


def route(text):
    head, *blocks = re.split(r"^\[\[domain\]\][ \t]*\n", text, flags=re.M)
    if not blocks:
        raise SystemExit("no [[domain]] entries: nothing changed")
    db_uri = field(blocks[0], "db_uri") or ""
    for host in (HOST, "www." + HOST):
        if not any(field(b, "host") == host and field(b, "path_prefix") is None for b in blocks):
            blocks.append(f'host = "{host}"\nbackend = "open_runo"\nbackend_addr = "{ADDR}"\ndb_uri = "{db_uri}"\n')
    return head + "".join("[[domain]]\n" + b.rstrip("\n") + "\n\n" for b in blocks)


if __name__ == "__main__":
    path = sys.argv[1]
    with open(path, encoding="utf-8") as f:
        new = route(f.read())
    with open(path, "w", encoding="utf-8") as f:
        f.write(new)
    print(f"{HOST} -> {ADDR}")
