import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkVersion, syncVersion, prepareRelease, installers } from './release.mjs';

test('release tags match the app and fit the Windows installer version fields', () => {
  assert.equal(checkVersion('1.2.3', 'v1.2.3'), 'v1.2.3');
  for (const invalid of ['1.0', '01.0.1', '1.2.3-beta', '256.0.0', '0.256.0', '0.0.65536']) {
    assert.throws(() => checkVersion(invalid));
  }
  assert.throws(() => checkVersion('1.2.3', 'v1.2.4'));
});

test('version bumps change only the desktop application, including on Windows', () => {
  const cargo = '[package]\r\nname = "stick"\r\nversion = "0.1.0"\r\n';
  const lock = cargo.replace('[package]', '[[package]]') + '[[package]]\nname = "stick-net"\nversion = "0.1.0"\n';
  for (const text of [cargo, lock]) {
    assert.equal(syncVersion(text, '1.2.3'), text.replace('0.1.0', '1.2.3'));
  }
  assert.throws(() => syncVersion('[package]\nname = "stick-history"\nversion = "0.1.0"', '1.2.3'));
});

test('a release needs exactly the expected non-empty installers before writing checksums', t => {
  const dir = mkdtempSync(join(tmpdir(), 'stick-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const files = Object.keys(installers);
  assert.deepEqual(files.map(file => file.split('.').at(-1)).sort(), ['deb', 'dmg', 'exe', 'msi']);
  for (const file of files.slice(1)) writeFileSync(join(dir, file), 'abc');
  assert.throws(() => prepareRelease(dir));
  writeFileSync(join(dir, files[0]), '');
  assert.throws(() => prepareRelease(dir));
  writeFileSync(join(dir, files[0]), 'abc');
  writeFileSync(join(dir, 'unrelated.txt'), 'abc');
  assert.throws(() => prepareRelease(dir));
  rmSync(join(dir, 'unrelated.txt'));
  prepareRelease(dir);
  const sums = readFileSync(join(dir, 'SHA256SUMS.txt'), 'utf8');
  for (const file of files) {
    assert.ok(sums.includes('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  ' + file + '\n'));
  }
});
