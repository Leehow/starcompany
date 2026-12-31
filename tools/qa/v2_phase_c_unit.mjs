import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, existsSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { groups } from '../../web/js/v2/shell/orders.js';
import { cancelWork } from '../../web/js/v2/shell/outliner.js';
import { lordSteps } from '../../web/js/lord_tutorial.js';
import { corpSteps } from '../../web/js/corp_tutorial.js';
const read = (file) => readFileSync(file, 'utf8');
function walk(load) {
  const files = new Map();
  function visit(file) {
    if (files.has(file)) return;
    const source = load(file);
    files.set(file, source);
    // The shell is bootstrapped using new URL(...,import.meta.url) before import(url.href).
    for (const [, rel] of source.matchAll(
      /(?:\bfrom\s*|\bimport\s*\(?\s*|new\s+URL\(\s*)['"](\.[^'"]+\.js)['"]/g,
    ))
      visit(join(dirname(file), rel));
  }
  visit('web/js/v2_client.js');
  return files;
}
const graph = walk(read);
test('V2 dynamic bootstrap, all modules, inline styles, overlays, CSS layers and art', async () => {
  const files = new Set(graph.keys());
  for (const p of readdirSync('web/js/v2', { recursive: true }).filter((p) => p.endsWith('.js')))
    files.add(join('web/js/v2', p));
  assert.ok(graph.has('web/js/v2/shell/command_shell.js'));
  let dynamic = 0,
    images = 0;
  for (const file of files) {
    await import(pathToFileURL(file));
    const source = read(file).replace(/\/\*[\s\S]*?\*\//g, '');
    assert.doesNotMatch(
      source,
      /<dialog\b|\bshowModal\s*\(|createElement\(['"]dialog['"]\)|\/legacy\/(?:\w+_adapter|finance)\.js/,
    );
    for (const [, q, body] of source.matchAll(/\bstyle\s*=\s*(["'])([\s\S]*?)\1/g)) {
      for (const value of body.split(';').filter(Boolean)) {
        assert.match(
          value,
          /^(?:--[\w-]+|width|left|top|background-color|background|color|fill|flex):\$\{.+\}%?$/,
          file + ' ' + q + body,
        );
      }
      dynamic++;
    }
    for (const [tag] of source.matchAll(/<img\s[^>]+>/g)) {
      assert.match(tag, /decoding="sync"/, file);
      images++;
    }
  }
  for (const f of ['corp_adapter', 'lord_adapter', 'finance'])
    assert.ok(!existsSync('web/js/v2/legacy/' + f + '.js'));
  const entry = read('web/css/entry_v2.css');
  assert.doesNotMatch(entry, /\blegacy\b|!important/);
  for (const [, path] of entry.matchAll(/@import url\("(.+?)"\)/g)) {
    assert.match(path, /^\.\/v2\//);
    assert.doesNotMatch(read(join('web/css', path)), /!important/);
  }
  const assets = JSON.parse(read('docs/design/ui_refactor/art_requests.json')).assets;
  assert.equal(assets.length, 8);
  const src = [...graph.values()].join('\n');
  for (const { target_path } of assets) {
    assert.ok(src.includes(target_path.split('/').pop().replace('.jpg', '')), target_path);
    assert.equal(readFileSync(target_path).readUInt16BE(), 0xffd8);
  }
  console.log({
    reachable: graph.size,
    imports: files.size,
    images,
    dynamic,
    static: 0,
    modals: 0,
    adapters: 0,
    art: assets.length,
  });
});
test('Two sets of tutorial IDs are registered at their point of use', () => {
  const config = JSON.parse(read('data/v2/ui/ux_and_tutorials.json'));
  const source = [...graph.values()].join('\n');
  for (const [role, plan] of [
    ['lord', lordSteps],
    ['corp', corpSteps],
  ]) {
    const steps = config[role + '_tutorial'].steps;
    assert.deepEqual(
      Object.keys(plan),
      steps.map((x) => x.id),
    );
    for (const x of steps) assert.ok(source.includes('data-tutorial-target="' + x.id + '"'), x.id);
  }
});
test('Schema and pre-refactor command entry audit, including generic timed cancellations', () => {
  const schema = JSON.parse(
    execFileSync('./target/release/examples/phase_b_qa_views', ['schema'], { encoding: 'utf8' }),
  );
  const names = new Set(schema.map((x) => x.command));
  const server = read('crates/sc-core/src/v2/types.rs')
    .split("pub fn kind_name(&self) -> &'static str {")
    .at(-1)
    .split('pub fn schema_catalog')[0];
  assert.deepEqual(
    new Set([...server.matchAll(/"([a-z_0-9]+)"/g)].map((m) => m[1])),
    new Set([...names, 'system_switch_controller']),
  );
  const source = [...graph.values()].join('\n');
  const native = new Set(
    [...source.matchAll(/(?:\btype\s*:\s*|\bdata-(?:submit|cmd)=)['"]([a-z_0-9]+)['"]/g)]
      .map((m) => m[1])
      .filter((name) => names.has(name)),
  );
  // Both buttons use the same server-projected manpower row.
  for (const command of ['draft_and_train_crew', 'demobilize_crew']) {
    assert.ok(read('web/js/v2/lord/warroom.js').includes("'" + command + "'"));
    native.add(command);
  }
  const supplemental = new Set(Object.values(groups).flat());
  const timed = new Set(
    [...read('crates/sc-core/src/v2/timed_ops.rs').matchAll(/cancel_command:\s*"([\w]+)"/g)].map((m) => m[1]),
  );
  for (const type of timed) {
    const cmd = cancelWork({ cancel_command: type, job_id: 'J', target_id: 'T' });
    assert.deepEqual(
      Object.keys(cmd).sort(),
      ['type', ...schema.find((x) => x.command === type).fields.map((f) => f.name)].sort(),
    );
  }
  const mapped = new Set([...native, ...supplemental, ...timed]);
  assert.ok(source.includes('data-replaces="queue_factory"'));
  assert.deepEqual(new Set([...mapped, 'queue_factory']), names);
  const before = walk((p) =>
    execFileSync('git', ['show', '1417202:' + p], { encoding: 'utf8', maxBuffer: 4e6 }),
  );
  const old = [...before.values()].join('\n');
  const prior = [...names].filter((n) => old.includes("'" + n + "'") || old.includes('"' + n + '"'));
  assert.deepEqual(
    prior.filter((n) => !mapped.has(n)),
    [],
  );
  console.log({
    schema: names.size,
    prior: prior.length,
    mapped: mapped.size,
    native: native.size,
    supplemental: supplemental.size,
    timed: timed.size,
    redirect: 1,
  });
});
