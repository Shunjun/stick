import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const installers = {
  'Stick-Windows-x64-Setup.exe': 'Windows x64 · 个人安装（推荐）',
  'Stick-Windows-x64.msi': 'Windows x64 · MSI 安装包',
  'Stick-macOS-universal.dmg': 'macOS · Apple 芯片和 Intel 通用版',
  'Stick-Linux-amd64.deb': 'Linux · Debian / Ubuntu amd64',
};

export function checkVersion(version, tag = `v${version}`) {
  const [major, minor, patch] = version.split('.').map(Number);
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)
      || major > 255 || minor > 255 || patch > 65535 || tag !== `v${version}`) {
    throw Error(`Invalid version or tag: ${version}, ${tag}. Expected vMAJOR.MINOR.PATCH (max 255.255.65535)`);
  }
  return tag;
}

export function syncVersion(text, version) {
  const field = /^(name = "stick"\r?\nversion = )"[^"]+"/m;
  if (!field.test(text)) throw Error('Cannot find the stick package version');
  return text.replace(field, `$1"${version}"`);
}

function validateOrSync(sync) {
  const version = JSON.parse(readFileSync('package.json')).version;
  const lock = JSON.parse(readFileSync('package-lock.json'));
  const tag = checkVersion(version, process.env.GITHUB_REF_TYPE === 'tag' ? process.env.GITHUB_REF_NAME : undefined);
  if (lock.version !== version || lock.packages[''].version !== version) {
    throw Error('package-lock.json version mismatch');
  }
  const files = ['src-tauri/Cargo.toml', 'src-tauri/Cargo.lock', 'src-tauri/tauri.conf.json'];
  for (const path of files) {
    const original = readFileSync(path, 'utf8');
    const updated = path.endsWith('.json')
      ? original.replace(/"version": "[^"]+"/, `"version": "${version}"`)
      : syncVersion(original, version);
    if (path.endsWith('.json') && JSON.parse(updated).version !== version) throw Error(`Invalid ${path}`);
    if (original === updated) continue;
    if (!sync) throw Error(`Version mismatch in ${path}. Run npm version to update desktop manifests.`);
    writeFileSync(path, updated);
  }
  if (sync && process.env.npm_config_git_tag_version !== 'false') execFileSync('git', ['add', '--', ...files]);
  return tag;
}

export function prepareRelease(dir) {
  const names = Object.keys(installers).sort();
  if (readdirSync(dir).sort().join('\n') !== names.join('\n')) {
    throw Error(`Expected exactly these installers: ${names.join(', ')}`);
  }
  const sums = names.map(name => {
    const bytes = readFileSync(join(dir, name));
    if (!bytes.length) throw Error(`Empty installer: ${name}`);
    return `${createHash('sha256').update(bytes).digest('hex')}  ${name}\n`;
  });
  writeFileSync(join(dir, 'SHA256SUMS.txt'), sums.join(''));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const mode = process.argv[2];
  const tag = validateOrSync(mode === 'sync');
  if (mode === 'prepare') {
    prepareRelease('installers');
    const base = `${process.env.GITHUB_SERVER_URL}/${process.env.GITHUB_REPOSITORY}/releases/download/${tag}`;
    const links = Object.entries(installers).map(([name, title]) => `- [${title}](${base}/${name})`);
    writeFileSync('release-notes.md', [
      '## 下载安装包', '', ...links, '', `[SHA-256 校验文件](${base}/SHA256SUMS.txt)`, '',
      'Windows 安装包未使用发布者证书签名。macOS 采用临时签名，未经 Apple 公证，首次打开可能被拦截。[苹果官方说明](https://support.apple.com/zh-cn/102445)',
      '', '启动后在 Windows 系统托盘或 Mac 菜单栏找到 Stick。左键打开历史记录，右键进入设置。', '',
    ].join('\n'));
  }
  console.log(tag);
}
