const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { collect, parse, target } = require('../lib');

test('reads several folders and files, leaves secrets, refuses paths outside', () => {
  const base = fs.mkdtempSync(path.join(os.tmpdir(), 'gtr-'));
  const a = path.join(base, 'x', 'app');
  const b = path.join(base, 'y', 'app');
  const outside = path.join(base, 'outside');
  for (const d of [a, b, outside]) fs.mkdirSync(d, { recursive: true });
  fs.writeFileSync(path.join(a, 'a.js'), 'AAA');
  fs.writeFileSync(path.join(a, '.env'), 'HIDDEN');
  fs.writeFileSync(path.join(b, 'b.js'), 'BBB');
  fs.symlinkSync(outside, path.join(a, 'link'), 'junction');
  const got = collect([a, b], [path.join(b, 'b.js')]);
  assert.deepStrictEqual(got.labels, ['app', 'app-2']);
  assert.ok(got.context.includes('AAA') && got.context.includes('BBB') && !got.context.includes('HIDDEN'));
  assert.strictEqual(got.count, 3);
  assert.strictEqual(target('app-2/src/n.js', got.roots, got.labels), path.join(b, 'src', 'n.js'));
  for (const bad of ['app/../x', 'other/x', '/etc/passwd', 'app/.git/config', 'app/link/x', 'app/.env', 'app/C:/x']) {
    assert.strictEqual(target(bad, got.roots, got.labels), null, bad);
  }
  assert.deepStrictEqual(parse('=== FILE: app/n.md ===\n```md\n# t\n```\n=== END ===\nnote'), [{ name: 'app/n.md', body: '# t\n' }]);
});
