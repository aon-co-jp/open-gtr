// File handling of the extension, without VS Code, so that it can be tested with node.
const fs = require('fs');
const path = require('path');

const SKIP_DIRS = new Set(['.git', 'node_modules', 'target', 'dist', 'build', 'out', '.venv', '__pycache__', '.ssh', '.gnupg']);
// Files that usually hold secrets are never read and never written.
const SECRET = /(^\.env)|(^id_(rsa|ed25519|ecdsa))|\.(pem|key|pfx|p12|gpg|asc|keystore|jks)$|(password|passwd|secret|token|credential|パスワード)/i;
const FILE_LIMIT = 100 * 1024;
const TOTAL_LIMIT = 200000;

function collect(folders, files) {
  const roots = folders.map((f) => path.resolve(f));
  // Two folders may have the same name, so each gets its own label.
  const labels = roots.map((r, i) => {
    const name = path.basename(r) || 'folder';
    return roots.findIndex((o) => path.basename(o) === path.basename(r)) === i ? name : `${name}-${i + 1}`;
  });
  const parts = [];
  const skipped = [];
  let total = 0;
  const add = (full, shown) => {
    if (SECRET.test(path.basename(full))) return skipped.push(`${shown} (秘密の可能性 / may hold secrets)`);
    const stat = fs.statSync(full);
    if (stat.size > FILE_LIMIT) return skipped.push(`${shown} (大きすぎる / too large)`);
    const data = fs.readFileSync(full);
    if (data.includes(0)) return skipped.push(`${shown} (テキストではない / not text)`);
    const text = data.toString('utf8');
    if (total + text.length > TOTAL_LIMIT) return skipped.push(`${shown} (合計の上限 / total limit)`);
    total += text.length;
    parts.push(`=== FILE: ${shown} ===\n${text}\n=== END ===`);
  };
  const walk = (dir, shown) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      if (e.isDirectory()) {
        if (!SKIP_DIRS.has(e.name)) walk(path.join(dir, e.name), `${shown}/${e.name}`);
      } else if (e.isFile()) add(path.join(dir, e.name), `${shown}/${e.name}`); // links are not followed
    }
  };
  roots.forEach((r, i) => walk(r, labels[i]));
  files.forEach((f) => add(path.resolve(f), `attached/${path.basename(f)}`));
  return { roots, labels, context: parts.join('\n'), count: parts.length, skipped };
}

function parse(reply) {
  const out = [];
  const re = /^=== FILE: (.+?) ===\r?\n([\s\S]*?)\r?\n=== END ===/gm;
  let m;
  while ((m = re.exec(reply))) {
    let body = m[2];
    const fence = body.match(/^```[^\n]*\n([\s\S]*)\n```\s*$/);
    if (fence) body = fence[1];
    out.push({ name: m[1].trim(), body: body + '\n' });
  }
  return out;
}

// The full path for a name from the model, or null if it would leave the chosen folders.
function target(name, roots, labels) {
  const parts = name.replace(/\\/g, '/').split('/');
  let i = labels.indexOf(parts[0]);
  if (i >= 0) parts.shift();
  else if (roots.length === 1) i = 0;
  else return null;
  if (!parts.length || parts.some((p) => !p || p === '.' || p === '..' || p.includes(':') || SKIP_DIRS.has(p.toLowerCase()))) return null;
  if (SECRET.test(parts[parts.length - 1])) return null;
  const full = path.join(roots[i], ...parts);
  // A link inside the folder must not lead outside it.
  let exists = full;
  while (!fs.existsSync(exists)) {
    try { if (fs.lstatSync(exists).isSymbolicLink()) return null; } catch { /* not there */ }
    exists = path.dirname(exists);
  }
  const rel = path.relative(fs.realpathSync(roots[i]), fs.realpathSync(exists));
  return rel.startsWith('..') || path.isAbsolute(rel) ? null : full;
}

module.exports = { collect, parse, target };
