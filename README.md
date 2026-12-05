![img.png](img.png)
# 礼记

用 Tauri 2 重构的本地礼单应用。前端沿用原项目的 **原生 HTML + CSS + JavaScript**，后端改为 **Rust + SQLite**，不再依赖 Python / pywebview / PyInstaller / Chaquopy。

## 目录结构

```
frontend/                 原生前端
  index.html
  static/style.css
  static/js/bridge.js     Tauri 适配层：fetch('/api/...') -> Rust command
  static/js/*.js
  templates/*.html
src-tauri/
  src/main.rs             Tauri 入口
  src/lib.rs              Builder / setup
  src/db.rs               SQLite 数据访问与聚合
  src/api.rs              API 分发、Excel 导入导出、保存文件
  src/xlsx.rs             XLSX 读写封装
  resources/gift          初始数据库
  icons/                  应用图标
  tauri.conf.json
.github/workflows/build.yml
```

## 与原项目的差异

- 后端全部用 Rust 重写：`rusqlite` 负责 SQLite，`calamine` 读 Excel，`rust_xlsxwriter` 写 Excel。
- 原 Python 的 `GET/POST/PUT/DELETE /api/...` 接口全部保留；前端几乎不用改，只新增 `bridge.js` 把 `fetch` 转到 Tauri `invoke`。
- 数据库表结构（`relation` / `cate` / `gift` / `income` / `expenses`）保持不变，首次运行会把 `resources/gift` 复制到应用数据目录，之后不会覆盖已有数据。
- 导出文件通过 Rust `save_file` command 写入系统下载目录，不再依赖 `window.pywebview.api.save_file`。
- Tauri 移动端支持目前标记为实验性；桌面端 Win/macOS 是成熟方案。

## 本地运行

需要 Node.js LTS、Rust 稳定版（Tauri 2.13 要求 Rust ≥ 1.92）以及各平台系统依赖。

```sh
npm install
npm run tauri dev
```

构建当前平台安装包：

```sh
npm run tauri build
```

> 注：在较新的 macOS（如 macOS 26）上，Tauri 2.13 的 DMG 打包脚本可能因为 `hdiutil` 命令弃用而失败，但 `.app` 会正常生成。CI 里若遇到同样问题，可先只用 `--bundles app` 出 App Bundle，再单独制作 DMG。

首次跑 Android 前需要初始化 Android 工程：

```sh
npm run tauri android init
npm run tauri android dev
npm run tauri android build -- --apk --target aarch64
```

## GitHub 三端打包

推送 `v*` 标签或在 Actions 页手动触发「打包三端客户端」：

```sh
git tag v1.0.0 && git push origin v1.0.0
```

流水线只产出三个安装包，汇总到一个 Release：

- `windows-latest`：NSIS `liji_1.0.0_x64-setup.exe`
- `macos-latest`：Apple 芯片 `liji_1.0.0_aarch64.dmg`
- `ubuntu-22.04`：arm64 `liji_1.0.0_arm64.apk`（已签名）
- 汇总 job 先删除旧 Release 再重建，保证 Release 里只有这三个文件

### Android 签名

仓库内置固定签名 `.github/android/liji-release.p12`（PKCS12，别名 `liji`，密码 `liji2026`）。
CI 里用 `keytool` 把它转成 JKS 后写入 `keystore.properties`，因此产出的 APK 是已签名的，
可以直接安装，且后续版本升级不会因签名变化而失败。

> 这是自签名证书，不是 Google Play 上架用的 upload key。若要上架应用商店，
> 请自行生成正式 keystore 并把 `.github/android/liji-release.p12` 替换掉。

Windows / macOS 代码签名是可选的，但正式发布强烈建议配置：不签名会产生 SmartScreen 警告；macOS 未签名/未公证的 Apple Silicon 包会提示“已损坏”。按 Tauri 官方文档配置证书 secrets 后，在 `build.yml` 的桌面 job 里加上对应签名步骤即可。

## 数据兼容

旧项目 `gift` 数据库文件已复制到 `src-tauri/resources/gift`。升级安装不会覆盖用户已有数据；如果需要在开发时重置，删除应用数据目录里的 `gift` 文件即可重新从种子复制。

应用数据目录位置：

- macOS：`~/Library/Application Support/com.liji.app/gift`
- Windows：`%APPDATA%\com.liji.app\gift`
- Android：应用私有目录
