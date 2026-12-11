# Stick

Stick 在同一局域网内同步纯文本剪贴板，支持链接。Windows 和 macOS 自动收发。iPhone 和 Android 在前台接收，用户可通过“导入剪贴板”或系统分享菜单主动发送。所有端都能搜索、复制与删除本机历史。

## 配对与使用

1. 两台设备接入允许设备互访的 IPv4 局域网。在第一台打开“设备与配对”，创建邀请，通过双方信任的私密通道传给另一台。
2. 在第二台粘贴邀请并加入。邀请有效期为两分钟，一次有效。成员再次创建邀请会替换其上一个邀请。新成员也可以邀请其他设备。
3. 等待目标设备显示在线，再复制或发送文本。确认数表示接收端已提交到本机 SQLite。断线、应用启动和移动端恢复前台都不会补发历史或当前剪贴板。复制历史会产生一次新发送。
4. 桌面接收文本后写入系统剪贴板。Windows/macOS 关闭窗口后保留托盘进程，可从托盘菜单退出。快捷键 Ctrl+Alt+Shift+V（macOS 使用 Command+Option+Shift+V）唤起窗口。移动端接收文本后展示在历史中，点“复制”才会写入系统剪贴板。
5. Android 分享纯文本到 Stick 后确认发送。iOS 分享扩展暂存最近一次分享，打开 Stick 时预览并确认发送或取消。分享界面本身不建立网络连接。

Windows/macOS 快速粘贴：在编辑器中按 Ctrl+Shift+V（macOS 为 Command+Shift+V）或在托盘菜单选择 Quick Paste。最近的文本卡片显示在编辑器所在屏幕的工作区底部。用左右方向键选择、Enter 粘贴、Esc 取消。浏览期间焦点留在原编辑器。按 Ctrl+F／Command+F 或点击搜索框，才会把焦点交给原生输入框，可用中文输入法组词。粘贴前会恢复并核验原输入目标，切换应用会取消操作。快速粘贴仅写本机剪贴板，不新增历史或重新发送。macOS 如提示权限，请在「系统设置 → 隐私与安全性 → 辅助功能」允许 Stick；快捷键冲突时可用托盘菜单，或释放快捷键后重启 Stick。

本机和远端的复制按完整 UTF-8 文本合并。再次复制会将原条目移至顶部，更新来源与时间，并正常发送和确认。大小写、空格或换行不同的文本分别保留。快速粘贴保持历史顺序。每条最多 256 KiB。历史同时限制在 1,000 条和 8 MiB 文本，超限淘汰最早记录。SQLite 另外保留最近 8,192 个远端事件标识用于去重和确认，以及最多 128 个已知设备。身份和组密钥保存在私有应用数据目录的 `identity.json`，历史保存在同目录的 `history.sqlite`。删除历史不会退出已加入的组。邀请令牌会被宿主从剪贴板采集、手动发送及远程入库中排除。

## 构建与运行

在仓库根目录安装当前 Rust stable、Node.js 22 或更高版本，以及对应平台的 Tauri 2 前置依赖。Windows 需要 MSVC C++ Build Tools、Windows SDK 与 WebView2。macOS 需要 Xcode 和命令行工具。Linux 开发使用 GTK 3、WebKitGTK 4.1、C 编译器及 pkg-config。Debian 打包还需安装 libayatana-appindicator3-dev。[Tauri 开发环境](https://v2.tauri.app/start/prerequisites/)

```sh
npm ci
npm run check
npm run build
npm run tauri -- dev
```

运行 `npm run tauri -- build` 生成当前桌面系统的发行包，默认位置为 `src-tauri/target/release/bundle/`。系统防火墙需要允许 Stick 在受信任的局域网内监听 TCP 和发现服务。mDNS 使用 UDP 5353，设备间 TCP 端口由系统分配。iOS 和支持局域网隐私设置的 macOS 首次运行时需允许“本地网络”。Linux 回退实现使用 GTK 的剪贴板所有权变更通知，建议在 X11 会话中验证；Wayland 下须按合成器实际提供的剪贴板权限验收。

### Android

配置 Android Studio 的 JDK、Android SDK、NDK、`JAVA_HOME`、`ANDROID_HOME` 和 `NDK_HOME`。连接已启用调试的物理设备。在仓库根目录执行：

```sh
npm run tauri -- android init
python3 src-tauri/mobile/prepare-android.py
npm run tauri -- android dev
npm run tauri -- android build --apk
```

初始化或重新生成 Gradle 工程后运行准备脚本。它安装 Activity、文本分享 Intent 过滤器、网络与前台 Wi-Fi 组播权限，并关闭应用数据备份。发布包按 Android 的签名流程配置 keystore。[Tauri Android 签名](https://v2.tauri.app/distribute/sign/android/)

### iPhone

在 macOS 安装 Xcode、XcodeGen、CocoaPods 和 Ruby。为应用 ID `io.stickclip.app` 和扩展 ID `io.stickclip.app.share` 配置同一开发团队、应用组 `group.io.stickclip.app` 和相应签名描述文件。若使用自己的组织标识，同时替换 Tauri 配置、两个原生端使用的 App Group、Android 包名及 JNI 符号。iOS 最低版本为 14。

```sh
npm run tauri -- ios init
ruby src-tauri/mobile/prepare-ios.rb
npm run tauri -- ios dev
npm run tauri -- ios build
```

准备脚本将 Share Extension 嵌入应用，给两端添加 App Group 权限，注册 `_stick-v1._tcp`，并重新生成 Xcode 项目。每次重新初始化后运行。普通成员通过系统 Bonjour 发现。首次触发本地网络授权后，如系统提示影响首次发现，将应用切到后台再返回。

## 验证

```sh
cargo test --manifest-path crates/stick-net/Cargo.toml --locked
cargo test --manifest-path src-tauri/history/Cargo.toml --locked
cargo check --manifest-path src-tauri/Cargo.toml --all-targets --locked
npm run check
npm run build
```

GTK 原生监听可在隔离的 Xvfb 显示器上运行。预期输出为两次外部通知，启动和自身写入均产生零次采集。

```sh
cc src-tauri/native/tests/gtk_watch.c src-tauri/native/linux.c $(pkg-config --cflags --libs gtk+-3.0) -o /tmp/stick-gtk-watch
xvfb-run -a /tmp/stick-gtk-watch
```

已安装 WebKitWebDriver、Xvfb 和 D-Bus 时，可启动两个隔离的 Tauri 进程，验证真实前端和 IPC 命令、邀请、ACK 与回写抑制。若设置了 CARGO_TARGET_DIR，请相应替换可执行文件路径。

```sh
cargo build --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol
python3 src-tauri/native/tests/linux_e2e.py src-tauri/target/debug/stick
```

本次 Linux 开发验证生成了 amd64 调试版 Debian 安装包，并在隔离显示器中启动两个宿主。已覆盖 SQLite 保留和重开、重复事件、重复文本、邀请过滤及 Xvfb 下的 GTK 原生监听。Windows、macOS、iPhone、Android 的原生打包、系统弹窗与设备互通仍需对应构建机和真机验收。

| 验收环境 | 操作 | 预期 |
| --- | --- | --- |
| Windows + macOS | 启动前复制文本；加入同一组；连续复制两次相同文本；关闭窗口并通过托盘或快捷键重开 | 启动不会采集旧内容；两次复制共用一条置顶历史，每次发送各有一次确认；远端回写不回环；隐藏窗口期间继续同步 |
| iPhone + 桌面 | 允许本地网络；前后台切换；从 Safari 分享链接；打开 Stick 确认；拒绝一次粘贴授权 | 后台设备下线，恢复后只接收新事件；分享需要用户确认；拒绝粘贴时看到可读错误 |
| Android + 桌面 | 从分享菜单将纯文本送到冷启动和已打开的 Stick；切后台时复制其他应用文字；恢复后手动导入 | 分享产生一次发送；恢复不自动导入；手动导入后可见送达数 |
| 三台成员 | A 邀请 B，B 邀请 C，关闭 A；B 与 C 发送文本；断开 C 时再复制，随后重连 C | A 离线后 B、C 仍能直连；离线期间的复制不会在重连后出现 |
| 打包安装 | 安装各平台发行包，重启应用；复制超大文本、生成并复制邀请、接收大量历史 | 身份与组保持；超限得到可读反馈；邀请不进入历史；最早条目从数据库与已加载列表中淘汰 |

加密协议、邀请规则与连接资源上限见 [stick-net 文档](crates/stick-net/README.md)。
