// One-command release helper for Focus Ledger.
// Usage:
//   pnpm release <version> [--notes "本次更新说明"] [--dry-run] [--no-publish]
// Example:
//   pnpm release 0.1.3 --notes "支持周报/月报复制、Habitica 双引擎、撤销与备份"
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const root = process.cwd()
const args = process.argv.slice(2)
const dryRun = args.includes('--dry-run')
const noPublish = args.includes('--no-publish')
const notesIdx = args.indexOf('--notes')
const positional = args.filter((arg, index) => !arg.startsWith('--') && (notesIdx < 0 || index !== notesIdx + 1))

const tauriConfPath = join(root, 'src-tauri/tauri.conf.json')
const pkgPath = join(root, 'package.json')
const cargoPath = join(root, 'src-tauri/Cargo.toml')

const tauriConf = JSON.parse(readFileSync(tauriConfPath, 'utf8'))
const nextVersion = positional[0] || tauriConf.version
if (!/^\d+\.\d+\.\d+$/.test(nextVersion)) {
  console.error(`版本号必须是语义版本格式（例如 0.1.3），收到：${nextVersion}`)
  process.exit(1)
}
const notes = notesIdx >= 0 && args[notesIdx + 1] ? args[notesIdx + 1] : `Focus Ledger v${nextVersion}`

function run(cmd, cmdArgs, options = {}) {
  const label = `${cmd} ${cmdArgs.map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(' ')}`
  console.log(`\n▶ ${label}`)
  if (dryRun) return
  if (process.platform === 'win32' && cmd === 'pnpm') {
    execFileSync('cmd.exe', ['/d', '/s', '/c', 'pnpm', ...cmdArgs], { stdio: 'inherit', cwd: root, ...options })
    return
  }
  execFileSync(cmd, cmdArgs, { stdio: 'inherit', cwd: root, ...options })
}

// 1. Sync version across tauri.conf.json, package.json, and Cargo.toml
console.log(`目标版本：v${nextVersion}`)
console.log(`更新说明：${notes}`)
if (!dryRun) {
  tauriConf.version = nextVersion
  writeFileSync(tauriConfPath, JSON.stringify(tauriConf, null, 2))

  const pkg = JSON.parse(readFileSync(pkgPath, 'utf8'))
  pkg.version = nextVersion
  writeFileSync(pkgPath, `${JSON.stringify(pkg, null, 2)}\n`)

  const cargo = readFileSync(cargoPath, 'utf8')
  const updatedCargo = cargo.replace(/^version\s*=\s*"[^"]+"/m, `version = "${nextVersion}"`)
  writeFileSync(cargoPath, updatedCargo)
  console.log('✓ 已同步版本号至 tauri.conf.json、package.json、src-tauri/Cargo.toml')
} else {
  console.log('[dry-run] 将同步版本号至 tauri.conf.json、package.json、src-tauri/Cargo.toml')
}

// 2. Check signing key presence
if (!process.env.TAURI_SIGNING_PRIVATE_KEY) {
  console.error('✗ 未检测到环境变量 TAURI_SIGNING_PRIVATE_KEY，无法生成自动更新签名（.sig）。')
  process.exit(1)
}

// 3. Build signed NSIS installer
run('pnpm', ['tauri', 'build', '--bundles', 'nsis'])

// 4. Verify installer signature matches pubkey in tauri.conf.json
run('cargo', ['test', '--manifest-path', 'src-tauri/Cargo.toml', 'signed_installer_verifies_against_its_signature', '--', '--nocapture'])

// 5. Generate temp/latest.json
mkdirSync(join(root, 'temp'), { recursive: true })
run('node', ['scripts/update-manifest.mjs', '--notes', notes])

const installer = join(root, `src-tauri/target/release/bundle/nsis/FocusLedger_${nextVersion}_x64-setup.exe`)
const manifest = join(root, 'temp/latest.json')

if (noPublish) {
  console.log(`\n✓ 本地构建与清单已完成（--no-publish 跳过上传）：\n  - ${installer}\n  - ${manifest}`)
  process.exit(0)
}

if (!dryRun && (!existsSync(installer) || !existsSync(manifest))) {
  console.error(`✗ 缺少发布产物：${installer} 或 ${manifest}`)
  process.exit(1)
}

// 6. Push git tag & publish GitHub Release with installer + latest.json
const tag = `v${nextVersion}`
run('git', ['tag', '-f', tag])
run('git', ['push', 'origin', tag, '--force'])
run('gh', [
  'release', 'create', tag,
  installer, manifest,
  '--title', `Focus Ledger ${tag}`,
  '--notes', notes,
])

console.log(`\n🎉 已发布 ${tag}！客户端点击「检查更新」或重启应用即可自动拉取 v${nextVersion}。`)
