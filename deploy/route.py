"""Points easy-web.tokyo/open-gtr and runo.tokyo at open-gtr in open-web-server's domains.toml."""
import re
import sys

ADDR = "127.0.0.1:8199"


def field(block, name):
    m = re.search(rf'^{name}\s*=\s*"([^"]*)"', block, re.M)
    return m.group(1) if m else None


def route(text):
    head, *blocks = re.split(r"^\[\[domain\]\][ \t]*\n", text, flags=re.M)
    if not blocks:
        raise SystemExit("no [[domain]] entries: nothing changed")
    db_uri = field(blocks[0], "db_uri") or ""
    top = False
    for i, b in enumerate(blocks):
        if field(b, "host") == "runo.tokyo" and field(b, "path_prefix") is None:
            blocks[i] = re.sub(r"^backend_addr\s*=.*$", f'backend_addr = "{ADDR}"', b, flags=re.M)
            top = True
    for host in ("easy-web.tokyo", "runo.tokyo"):
        if not any(field(b, "host") == host and field(b, "path_prefix") == "/open-gtr" for b in blocks):
            blocks.append(
                f'host = "{host}"\nbackend = "open_runo"\nbackend_addr = "{ADDR}"\n'
                f'db_uri = "{db_uri}"\npath_prefix = "/open-gtr"\nstrip_prefix = true\n'
            )
    out = head + "".join("[[domain]]\n" + b.rstrip("\n") + "\n\n" for b in blocks)
    return out, top


if __name__ == "__main__":
    path = sys.argv[1]
    with open(path, encoding="utf-8") as f:
        new, top = route(f.read())
    with open(path, "w", encoding="utf-8") as f:
        f.write(new)
    print("runo.tokyo top page -> open-gtr" if top else
          "runo.tokyo has no top entry in domains.toml: only runo.tokyo/open-gtr was added")
