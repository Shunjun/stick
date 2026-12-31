# Stick

Stick 在同一局域网内同步剪贴板。桌面端自动识别文本、链接、颜色和图片，图片先同步预览，粘贴时按需获取原图。iPhone 和 Android 在前台接收文本，用户可通过“导入”或系统分享菜单主动发送文本。所有端都能搜索、复制与删除本机历史。

## 下载安装包

从 [最新 Release](https://github.com/Shunjun/stick/releases/latest) 选择对应系统，或者直接下载下表中的文件。

| 系统 | 安装包 |
| --- | --- |
| Windows x64 | [EXE 安装向导（推荐）](https://github.com/Shunjun/stick/releases/latest/download/Stick-Windows-x64-Setup.exe) · [MSI](https://github.com/Shunjun/stick/releases/latest/download/Stick-Windows-x64.msi) |
| macOS 11 及以上 | [通用 DMG，支持 Apple 芯片与 Intel](https://github.com/Shunjun/stick/releases/latest/download/Stick-macOS-universal.dmg) |
| Debian / Ubuntu amd64 | [DEB 安装包](https://github.com/Shunjun/stick/releases/latest/download/Stick-Linux-amd64.deb) |

每个版本附带 [SHA-256 校验文件](https://github.com/Shunjun/stick/releases/latest/download/SHA256SUMS.txt)。Windows 安装包没有发布者签名。macOS 应用使用临时签名，未经 Apple 公证，首次打开可能被拦截。确认来源可信后，可参照 [Apple 的说明](https://support.apple.com/zh-cn/102445) 操作。

## 剪贴板和快速粘贴

Windows 和 macOS 启动时默认仅显示系统托盘或菜单栏图标。左键点击打开历史浮层，右键菜单提供“快速粘贴”“设置”和“退出 Stick”。关闭设置窗口后继续在后台运行。点击浮层齿轮，或使用 Ctrl+Alt+Shift+V（macOS 为 ⌘⌥⇧V）打开设置。

设置窗口左侧是分类，右侧是对应的选项。可粘贴的记录都放在历史浮层。

- **通用**　设置登录时自动启动、自动记录图片和跨设备粘贴图片。选择底部、顶部、左侧或右侧，下次打开浮层时生效。默认在底部。
- **存储与清理**　配置历史保留时间、图片保留时间和条数上限。缩短保留期或降低上限会先显示即将清理的条数。
- **设备与配对**　创建或接受邀请，查看设备状态，导入剪贴板或手动发送文本。
- **快捷键**　查看当前平台的全局和浮层快捷键。

在浮层切换“全部、文本、链接、图片、颜色”，再输入关键词可缩小范围。Windows、macOS 的原生浮层每页 20 条，方向键可以连续翻页。Linux 和移动端从设置窗口点击“快速粘贴”，在应用内浮层查看记录，每次加载 30 条。旧版文本首次打开时自动归类。

- **文本和链接**　独立的 HTTP、HTTPS 或以 `www.` 开头的网址显示域名和原文。包含网址的整段文字保留为文本。
- **颜色**　支持带 `#` 的三、四、六、八位十六进制值，含数字和字母的六位色值（如 `FFC300`），以及常见的 RGB、RGBA、HSL 和 HSLA 写法。预览显示色块，复制保留大小写、空格和原格式。
- **图片**　桌面端可以记录剪贴板中的位图或截图，卡片展示缩略图，复制和粘贴使用原分辨率像素。内容同时包含非空纯文本和图片时优先记录文本。设置中的“自动记录图片”默认开启，关闭后仍可手动导入，已有图片保留。移动端只提供文本、链接和颜色筛选。
- **来源**　Windows 优先查询剪贴板所有者。macOS 优先使用收到复制或剪切指令时的前台应用，未收到指令时使用发现剪贴板变化时的前台应用。名称和图标只能作为线索。无法获取时使用设备名和类型图标。远端记录显示发送设备名。来源图标仅保存在本机。

Linux 应用内浮层可用方向键移动选择，回车或双击卡片复制，也可点卡片右上角的复制和删除按钮。复制文本、颜色或链接会重新发送给在线设备。

在 Windows 或 macOS 的编辑器中按 Ctrl+Shift+V 或 ⌘⇧V，也可在托盘菜单选择“快速粘贴”。面板出现在编辑器所在屏幕的工作区边缘。浏览时焦点留在原编辑器，粘贴前会核验原输入目标，切换应用会取消操作。快速粘贴只写本机剪贴板，不会新增历史或重新发送。

记录超出可见区域时，卡片旁会出现一条可拖动的细滚动条，不占用卡片空间。点击浮层外部即可关闭，点击原输入框也有效。

| 操作 | Windows | macOS |
| --- | --- | --- |
| 选择卡片 | Tab 或方向键 | Tab 或方向键 |
| 浏览时翻页 | Page Up / Page Down | Page Up / Page Down |
| 搜索，支持中文输入法 | Ctrl+F | ⌘F |
| 在搜索框中选择结果 | ↑ ↓ 或 Tab | ↑ ↓ 或 Tab |
| 复制并粘贴 | Enter 或双击 | Return 或双击 |
| 浏览时删除所选记录 | Ctrl+Backspace | ⌘⌫ |
| 关闭 | Esc | Esc |

### 自动粘贴权限

在密码框中也可以从历史浮层按回车或双击粘贴。Stick 会核对原来的输入目标，不读取密码框中的值。若目标应用禁止粘贴，该应用仍可能拒绝操作。

- **macOS**　首次启动时，如果缺少权限，Stick 会说明自动粘贴的用途。点击“打开系统设置”，在“隐私与安全性 → 辅助功能”开启 Stick。列表中没有 Stick 时，点按“＋”添加应用。引导会自动检查授权状态，返回 Stick 时也会重新检查。若系统仍未允许发送粘贴键，请退出并重新打开 Stick。
- **稍后再说**　跳过后不会在下次启动时重复弹窗。可点击历史浮层的“开启辅助功能”，或从“设置 → 通用 → 自动粘贴”再次开启。授权后请重新选择记录，Stick 不会补发上次的粘贴操作。
- **手动粘贴**　Mac 未授权、无法确认可编辑输入框或原输入框失去焦点时，回车或双击会把记录复制到系统剪贴板，屏幕顶部会短暂提示按 ⌘V 粘贴。切换应用仍会关闭浮层并取消选择。
- **Windows**　普通应用无需预先授权。目标窗口的权限更高时（例如以管理员身份运行），Windows 可能阻止 Stick 发送按键。浮层提示权限受限时，按回车复制，回到目标窗口按 Ctrl+V。

快捷键冲突时可用托盘菜单，或释放快捷键后重启 Stick。

### 从密码框复制

macOS 上，Stick 识别到密码框、安全输入状态或剪贴板的保密标记时，会跳过历史记录、手动导入和设备同步。系统剪贴板保持原样，可照常按 ⌘V。安全输入开启时，普通复制也可能被跳过。

开启辅助功能后，Stick 会在收到 ⌘C、⌘X 或相应的菜单通知时检查输入框类型，并在短时间内检查剪贴板是否更新。Stick 不读取输入框的值，也不拦截复制操作。对于没有通知的复制，约每秒检查一次剪贴板版本，版本未变时不读取内容。

这项保护有识别范围限制。未授权、应用隐藏输入框类型或来源切换过快时，没有保密标记的密码仍可能被记录和同步。其他平台目前没有这项来源过滤。

## 跨设备粘贴图片

开启图片记录与跨设备粘贴后，在线桌面设备收到缩略图，并向系统剪贴板登记延迟提供的图片格式。系统或应用读取格式时才请求原图。剪贴板管理器也可能提前读取。图片内容通过现有配对连接直接传送到请求设备，缓存仍受本机清理规则约束。已缓存的原图可离线使用。源设备离线、原图过期或被删除且本机没有缓存时会提示粘贴失败。

同步读取最多等待约 500 毫秒。超过等待时间后继续下载，原剪贴板仍有效时提示再次粘贴。后台完成下载不会模拟按键，也不会覆盖后续复制。目标编辑器决定实际插入位置，同一编辑器内的光标移动可能无法完整检测。

## 配对与使用

1. 两台设备接入允许设备互访的 IPv4 局域网。在第一台打开“设备与配对”，创建邀请，通过双方信任的私密通道传给另一台。
2. 在第二台粘贴邀请并加入。邀请有效期为两分钟，一次有效。成员再次创建邀请会替换其上一个邀请。新成员也可以邀请其他设备。
3. 等待目标设备显示在线，再复制或发送文本。确认数表示接收端已提交到本机 SQLite。断线、应用启动和移动端恢复前台都不会补发历史或当前剪贴板。在 Linux 或移动端应用内浮层复制文本历史会产生一次新发送。
4. 桌面接收文本后写入系统剪贴板。Windows/macOS 关闭窗口后保留托盘进程，可从托盘菜单退出。快捷键 Ctrl+Alt+Shift+V（macOS 使用 Command+Option+Shift+V）唤起窗口。移动端接收文本后展示在历史中，点“复制”才会写入系统剪贴板。
5. Android 分享纯文本到 Stick 后确认发送。iOS 分享扩展暂存最近一次分享，打开 Stick 时预览并确认发送或取消。分享界面本身不建立网络连接。

## 本机存储

本机和远端的复制按完整 UTF-8 文本合并。再次复制会将原条目移至顶部，更新来源与时间，并正常发送和确认。大小写、空格或换行不同的文本分别保留。快速粘贴保持历史顺序。每条文本最多 256 KiB，文本内容总计最多 8 MiB。相同像素的图片会合并，单张最多 16,777,216 像素，PNG 编码后最多 8 MiB。图片和缩略图共用 64 MiB，文本或图片超出各自容量时优先淘汰同类最早记录。全部历史默认最多 1,000 条，可设为 1 到 10,000 条。默认文本不按时间过期，图片保留 24 小时。图片按全局保留期与图片保留期中的较短者清理。启动、写入以及运行期间每分钟都会检查过期记录。SQLite 另外保留最近 8,192 个远端事件标识用于去重和确认，以及最多 128 个已知设备。身份和组密钥保存在私有应用数据目录的 `identity.json`，历史保存在同目录的 `history.sqlite`。删除历史不会退出已加入的组。邀请令牌会被宿主从剪贴板采集、手动发送及远程入库中排除。

## 构建与运行

在仓库根目录安装当前 Rust stable、Node.js 22 或更高版本，以及对应平台的 Tauri 2 前置依赖。Windows 需要 MSVC C++ Build Tools、Windows SDK 与 WebView2。macOS 需要 Xcode 和命令行工具。Linux 开发使用 GTK 3、WebKitGTK 4.1、C 编译器及 pkg-config。Debian 打包还需安装 libayatana-appindicator3-dev。[Tauri 开发环境](https://v2.tauri.app/start/prerequisites/)

```sh
npm ci
npm run check
npx playwright install chromium
npm run test:ui
npm run build
npm run tauri -- dev
```

`npm run build` 通过 Vite 把根目录的 `index.html` 和前端资源编译到 `dist/`。要生成桌面安装包，在对应系统运行以下命令。Tauri 会自动构建并嵌入前端，安装包位于 `src-tauri/target/<目标平台>/release/bundle/`。

| 构建系统 | 命令 | 目标平台 |
| --- | --- | --- |
| Windows | `npm run package:windows` | `x86_64-pc-windows-msvc` |
| macOS | 首次运行 `rustup target add aarch64-apple-darwin x86_64-apple-darwin`，然后运行 `npm run package:macos` | `universal-apple-darwin` |
| Linux | `npm run package:linux` | `x86_64-unknown-linux-gnu` |

系统防火墙需要允许 Stick 在受信任的局域网内监听 TCP 和发现服务。mDNS 使用 UDP 5353，设备间 TCP 端口由系统分配。iOS 和支持局域网隐私设置的 macOS 首次运行时需允许“本地网络”。Linux 回退实现使用 GTK 的剪贴板所有权变更通知，建议在 X11 会话中验证；Wayland 下须按合成器实际提供的剪贴板权限验收。

### 桌面版自动发布

[Desktop 工作流](https://github.com/Shunjun/stick/actions/workflows/desktop.yml) 在推送分支或提交 PR 时执行检查。推送 `release/*` 分支，或在 Actions 页面手动运行工作流并保持 `publish` 关闭，可以试打包。三个系统的测试安装包在该次运行的 Artifacts 中保留 7 天。

要发布下一版，在干净的默认分支上执行以下命令。将 `patch` 换成 `minor` 或 `major` 可以升次版本或主版本。

```sh
npm version patch
git push --atomic origin HEAD --follow-tags
```

`npm version` 会同步 npm、Tauri 和 Rust 应用版本，创建提交和 `vX.Y.Z` 标签。推送标签后，工作流会核对版本、运行测试、分别打包并验证安装包。四个文件齐全后，工作流生成 SHA-256 校验文件并自动发布 GitHub Release。已发布的版本不会被覆盖。

也可以在默认分支提交新版本号后，通过 Actions 手动运行并勾选 `publish`。这种方式会在构建成功后创建版本标签，适合还没有推送标签的新版本。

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
npm run test:ui
npm run build
```

在 Mac 上运行以下测试，验证密码来源过滤、手动导入、粘贴到密码框、权限丢失和焦点变化。测试模拟输入目标、剪贴板和按键投递，无需授予辅助功能权限。

```sh
clang -fobjc-arc -fblocks src-tauri/native/tests/macos_paste.m \
  -framework Carbon -framework AppKit -framework ApplicationServices -framework QuartzCore \
  -o /tmp/stick-macos-paste
/tmp/stick-macos-paste
clang -fobjc-arc -fblocks src-tauri/native/tests/macos_watch.m \
  -framework Carbon -framework AppKit -framework ApplicationServices \
  -o /tmp/stick-macos-watch
/tmp/stick-macos-watch
clang -fobjc-arc -fblocks src-tauri/native/tests/macos_shelf.m \
  -framework Carbon -framework AppKit -framework ApplicationServices -framework QuartzCore \
  -o /tmp/stick-macos-shelf
/tmp/stick-macos-shelf
```

GTK 原生监听可在隔离的 Xvfb 显示器上运行。预期输出为两次外部文本通知和一次外部图片通知，启动和自身写入均产生零次采集。

```sh
cc src-tauri/native/tests/gtk_watch.c src-tauri/native/linux.c $(pkg-config --cflags --libs gtk+-3.0) -o /tmp/stick-gtk-watch
xvfb-run -a /tmp/stick-gtk-watch
```

已安装 WebKitWebDriver、Xvfb 和 D-Bus 时，可启动两个隔离的 Tauri 进程，验证真实前端和 IPC 命令、邀请、ACK 与回写抑制。若设置了 CARGO_TARGET_DIR，请相应替换可执行文件路径。

```sh
cargo build --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol
python3 src-tauri/native/tests/linux_e2e.py src-tauri/target/debug/stick --images
```

加上 `--images` 需要 Python 的 PyGObject、GTK 3 和 GdkPixbuf。测试暂停源设备模拟慢连接，并验证再次粘贴、切换剪贴板、断线和本地缓存。Windows 测试 `native/tests/windows_panel.c` 和 `native/tests/windows_offer.c` 分别与对应的 `panel_windows.c` 和 `windows.c` 编译。`native/tests/windows_restricted.c` 单独编译，链接 user32、gdi32 和 imm32，模拟目标窗口拒绝访问与权限恢复。请在隔离桌面运行，部分测试会接管剪贴板。

| 验收环境 | 操作 | 预期 |
| --- | --- | --- |
| Windows + macOS | 分别关闭和开启登录启动，重新登录，左右键点击托盘或菜单栏图标，点击浮层齿轮 | 仅开启后自动运行，启动不弹窗，不常驻任务栏或 Dock。左键呼出历史，右键显示菜单，齿轮进入设置 |
| Windows + macOS | 启动前复制文本；加入同一组；连续复制两次相同文本；关闭窗口并通过托盘或快捷键重开 | 启动不会采集旧内容；两次复制共用一条置顶历史，每次发送各有一次确认；远端回写不回环；隐藏窗口期间继续同步 |
| 桌面剪贴板 | 复制一段文本、一个网址、一个 RGB 色值和一张截图，组合关键词和类型筛选，关闭自动记录图片 | 各类型结果独立，复制色值保留原文，粘贴图片保持尺寸，另一台桌面设备收到预览，读取剪贴板后才下载原图。关闭自动记录后不再收录新截图 |
| iPhone + 桌面 | 允许本地网络；前后台切换；从 Safari 分享链接；打开 Stick 确认；拒绝一次粘贴授权 | 后台设备下线，恢复后只接收新事件；分享需要用户确认；拒绝粘贴时看到可读错误 |
| Android + 桌面 | 从分享菜单将纯文本送到冷启动和已打开的 Stick；切后台时复制其他应用文字；恢复后手动导入 | 分享产生一次发送；恢复不自动导入；手动导入后可见送达数 |
| 三台成员 | A 邀请 B，B 邀请 C，关闭 A；B 与 C 发送文本；断开 C 时再复制，随后重连 C | A 离线后 B、C 仍能直连；离线期间的复制不会在重连后出现 |
| 打包安装 | 安装各平台发行包，重启应用；复制超大文本、生成并复制邀请、接收大量历史 | 身份与组保持；超限得到可读反馈；邀请不进入历史；最早条目从数据库与已加载列表中淘汰 |

加密协议、邀请规则与连接资源上限见 [stick-net 文档](crates/stick-net/README.md)。
