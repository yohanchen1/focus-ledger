// Builds the updater manifest (latest.json) for the current build.
// Usage: node scripts/update-manifest.mjs [--notes "text"]
// Reads the version from src-tauri/tauri.conf.json and the matching signed bundle
// FocusLedger_<version>_x64-setup.exe, writes temp/latest.json.
import { readFileSync, writeFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'

const root = process.cwd()
const conf = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'))
const version = conf.version
const repo = 'yohanchen1/focus-ledger'

const bundleDir = join(root, 'src-tauri/target/release/bundle/nsis')
// The built product name has no spaces because GitHub normalizes spaces in asset names,
// while minisign covers the exact file name. Select the artifact for this version only.
const built = `FocusLedger_${version}_x64-setup.exe`
if (!existsSync(join(bundleDir, built))) throw new Error(`no installer found: ${join(bundleDir, built)}`)
const asset = built
const signature = readFileSync(join(bundleDir, `${built}.sig`), 'utf8').trim()

const notesIndex = process.argv.indexOf('--notes')
const notes = notesIndex > 0 ? process.argv[notesIndex + 1] : `Focus Ledger v${version}`

const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
  platforms: {
    'windows-x86_64': {
      signature,
      url: `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(asset)}`,
    },
  },
}
const out = join(root, 'temp/latest.json')
writeFileSync(out, JSON.stringify(manifest, null, 2))
console.log(`latest.json → ${out}`)
console.log(`version ${version}, asset ${asset}, signature ${signature.length} chars`)
console.log(`上传 Release 附件：${asset} + latest.json`)
