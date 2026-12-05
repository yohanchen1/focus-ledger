# 发布流程 / Release process

Focus Ledger uses Tauri's updater: **设置 → 检查更新** reads `latest.json` from GitHub Releases, then downloads, verifies, installs, and restarts the app.

The NSIS installer shows a directory picker. A clean install defaults to `%LOCALAPPDATA%\FocusLedger`; after the user chooses a folder, it is remembered in `%LOCALAPPDATA%\FocusLedgerInstaller\install.ini` for reinstalls and passive updates. No install, uninstall, or folder-memory entries are written to the registry. When a pre-marker version updates for the first time, the passive installer shows the directory picker once (it cannot read that old version's registry-stored folder); after the selection, later updates stay silent and reuse the INI path.

## 一次性准备（已完成）

- 签名密钥对在 `%USERPROFILE%\.tauri\focus-ledger-updater.key{,.pub}`，**私钥绝不进仓库**。
- 用户级环境变量已设置（`TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`）。
- 公钥写在 `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`，它随仓库公开。

## 发一个新版本

```bash
# 1. 改版本号
#    src-tauri/tauri.conf.json 里的 "version"（前端 package.json 不用改）

# 2. 签名构建（产出 .exe 和 .exe.sig）
pnpm tauri build --bundles nsis

# 3. 生成更新清单 temp/latest.json（读取 .sig、公钥校验用的签名）
node scripts/update-manifest.mjs --notes "本次更新说明"

# 4. 打标签并发布（安装包 + 清单都要传）
git tag v0.2.0 && git push origin v0.2.0
gh release create v0.2.0 \
  "src-tauri/target/release/bundle/nsis/FocusLedger_0.2.0_x64-setup.exe" \
  temp/latest.json --title "Focus Ledger v0.2.0" --notes "更新说明"
```

客户端的更新端点固定为：

```
https://github.com/yohanchen1/focus-ledger/releases/latest/download/latest.json
```

`latest` 指向最新 Release，所以**只要把 `latest.json` 传进每个 Release**，新版本就会自动被所有客户端发现。

## 注意事项

- **版本号必须严格递增**：客户端比较的是语义版本，同版本不会提示更新。
- **`.sig` 必须和 `.exe` 同批产出**：签名对应的是那一个安装包，换包不换签名会验签失败。
- **GitHub 的 CDN 有几分钟缓存**：刚发布后客户端可能几分钟内还看不到新版本，属正常。
- 私有仓库需要给更新器配 `token`；本仓库是公开的，不需要。

## 手动验证

1. 构建一个版本号更高的清单并上传（见 `temp/latest.json` 的 `version` 字段），客户端点
   「检查更新」应提示「发现新版本 v…」。
2. 确认无误后把 `version` 改回正式版本号再重新发布。
