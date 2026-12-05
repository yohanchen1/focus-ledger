// Builds the updater manifest (latest.json) for the current build.
// Usage: node scripts/update-manifest.mjs [--notes "text"]
// Reads the version from src-tauri/tauri.conf.json and the signature produced by the
// signed build (Focus Ledger_*_x64-setup.exe.sig), writes temp/latest.json.
import { readFileSync, writeFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const root = process.cwd()
const conf = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'))
const version = conf.version
const repo = 'yohanchen1/focus-ledger'

const bundleDir = join(root, 'src-tauri/target/release/bundle/nsis')
// The bundle writes "Focus Ledger_<version>_x64-setup.exe"; the release asset uses
// underscores, so find the built file instead of guessing its name.
const built = readdirSync(bundleDir).find((name) => name.endsWith('_x64-setup.exe'))
if (!built) throw new Error(`no installer found in ${bundleDir}`)
// The signature's trusted comment names the file it covers ("FocusLedger_<v>_x64-setup.exe"),
// and minisign verifies that name, so the release asset must use exactly that name.
const asset = `FocusLedger_${version}_x64-setup.exe`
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
