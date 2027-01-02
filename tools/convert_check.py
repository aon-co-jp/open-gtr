#!/usr/bin/env python3
"""Inventory of what a converter has to handle. Reads files only; never runs the project.

  python3 -I convert_check.py fastapi <dir>   routes and FastAPI features (FastAPI -> RFastAPI)
  python3 -I convert_check.py poem <dir>      poem items in use (Rust+Poem -> Rust+RPoem)
"""
import collections, os, re, sys

RULES = {
    "fastapi": (".py", {"route": r"@\w+\.(get|post|put|patch|delete|websocket)\(", "Depends": r"\bDepends\(",
                        "BaseModel": r"class \w+\([^)]*BaseModel", "middleware": r"add_middleware\(|\.middleware\(",
                        "BackgroundTasks": r"\bBackgroundTasks\b", "router": r"include_router\("}),
    "poem": (".rs", {"handler": r"#\[handler\]", "route": r"\.at\(", "nest": r"\.nest\(", "middleware": r"\.with\(",
                     "extractor": r"\b(?:Json|Path|Query|Form|Data)\(", "openapi": r"\bpoem_openapi\b"}),
}


def inventory(kind, root):
    ext, rules = RULES[kind]
    count, files = collections.Counter(), 0
    for folder, dirs, names in os.walk(root):
        dirs[:] = [d for d in dirs if d not in (".git", "target", "node_modules", "venv", ".venv")]
        for name in names:
            path = os.path.join(folder, name)
            if not name.endswith(ext) or os.path.islink(path):
                continue
            with open(path, encoding="utf-8", errors="ignore") as f:
                text = f.read(2_000_000)
            files += 1
            count.update({k: len(re.findall(v, text)) for k, v in rules.items()})
    return files, count


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in RULES:
        sys.exit(__doc__)
    files, count = inventory(sys.argv[1], sys.argv[2])
    print("files", files)
    for key, value in count.items():
        print(key, value)
