# LinkShare 2.2.0

LinkShare 是用 Rust 和 Tauri 2 编写的局域网共享工具。它可以让同一家庭网络中的游戏机、手机和电脑使用这台电脑的 SOCKS5、HTTP、HTTPS 代理或系统网络。

- **网关模式**适合 Switch 等可以手动设置 IPv4 的设备。按首页显示的参数填写 IP、子网掩码、网关和 DNS。
- **混合代理模式**适合支持 HTTP 或 SOCKS5 的应用。将代理地址和端口设为首页显示的局域网地址和共享端口。

请仅在可信局域网内开启共享。具体设置、各平台依赖、UDP 支持范围及排障步骤见[使用说明](使用说明.txt)。

## 检测网站

点击「检测网络」右侧箭头，按名称或域名搜索。点选网站会立即检测，重启后仍会记住选择。内置 11 个网站，覆盖 Nintendo eShop、Nintendo Store 日本站、任天堂账号、Steam、PlayStation、Xbox 和通用网站。

在「添加网站」里可以保存最多 32 个自定义 HTTPS 地址。接受公网域名和路径，使用默认端口 443，拒绝账号、密码、IP、局域网域名、查询参数及片段。点击保存只更新列表与当前选择。用户可以在共享时编辑和删除自定义网站。

检测并行请求网页和查询该域名的 IPv4 记录，记录首次 HTTP 响应状态与耗时，不跟随重定向。Nintendo eShop 预设访问[港区公开商品页](https://ec.nintendo.com/HK/zh/titles/70010000009373)。实际登录、购买、下载和联机仍需在主机上验证。

## 构建

源码根目录同时包含 Cargo.toml 与 tauri.conf.json。界面、字体、图表均随应用编译，不依赖 Node.js 或远程前端服务器。建议使用最新稳定版 Rust 和 Cargo。第一次构建需要下载锁定的依赖。桌面系统库请参照 [Tauri 2 环境准备](https://v2.tauri.app/start/prerequisites/)。请在普通用户会话中运行。

### Windows x64

本包使用 GNU 目标。此次构建使用 Rust 1.101.0、Cargo、MinGW-w64 的 gcc 与 windres。运行环境需要 Microsoft Edge WebView2 Runtime。网关模式需要可用的 Npcap，混合代理可独立运行。项目已锁定 crates.io 依赖版本，首次编译需要下载依赖。

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"
Get-Command gcc.exe,windres.exe,rustc.exe,cargo.exe
.\build.ps1
```

默认产物为 `target\release\linkshare.exe` 和同目录的 `WebView2Loader.dll`。若设置了 `CARGO_TARGET_DIR`，产物在对应目录的 release 子目录中。两者放在一起运行。`.\build.ps1 -DebugBuild` 构建调试版本，已有完整本地 Cargo 缓存时可加 `-Offline`。发布时请一并带上 vendor 下的第三方许可和声明。

### Linux x86_64

本次以 Ubuntu 24.04 为基线。开发环境需安装编译工具、pkg-config、WebKitGTK 4.1、GTK 3、OpenSSL 和相关开发包，例如 `build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev libdbus-1-dev libxdo-dev`。使用其他发行版时请按系统选择对应包名。

```sh
cargo build --release --locked --bin linkshare
./target/release/linkshare
```

使用 `CARGO_TARGET_DIR` 时，相应调整路径。发布包对 Linux 使用 `CARGO_PROFILE_RELEASE_OPT_LEVEL=1` 和 `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=32`。可用 `ldd` 核对运行库。便携包不包含系统 WebKitGTK。Windows 和 Linux 版本均为本地构建。

### macOS

在安装了 Xcode Command Line Tools 和 Rust 的 Mac 上，在源码目录运行以下命令。

```sh
sh ./build-macos.sh
```

脚本编译本机架构，在 Cargo 产物目录的新子目录内生成 LinkShare.app，写入网络权限用途说明，使用本机临时签名并打印路径。未进行开发者签名或公证。本次仅在交叉编译环境完成 `cargo check --target aarch64-apple-darwin` 与脚本语法、plist 格式检查，未在 Mac 上打包或运行。

## 工作方式

- `src/main.rs` 用 Tauri 2 创建原生窗口，前端通过 `invoke('link_command')` 调用 Rust 命令。窗口仅允许首次载入内置界面，禁止外部导航和新窗口。
- `src/app.rs` 管理出口、网络设置、启停和手动检测。Windows 下使用当前用户的 DPAPI 加密配置。前端只收回已设置密码的标志，密码不回填。
- `src/config.rs` 处理 IPv4 网段选择、来源限制、静态代理地址及目标格式检查。网关地址服从本机已有网段冲突检测。默认接入一台设备。
- `src/relay.rs` 实现 Tokio 混合端口、TCP 双向复制、UDP 关联与流量统计。网关只在回环地址开放内部 SOCKS5 入口，混合模式仅绑定选中的局域网 IPv4。应用只做目标地址与域名格式筛选，交给外部代理解析的域名仍由代理控制，无法替代防火墙。
- `src/dial.rs` 实现 SOCKS5、HTTP CONNECT、TLS 加密到代理的 HTTPS CONNECT、电脑路由、DNS over HTTPS。TLS 使用平台的 native-tls 实现。协议转换默认不直连回退。代理协议无法转发 UDP 时，可选择仅使用 DNS 兼容模式。
- `src/windows.rs` 使用 Windows 网络适配器信息、任务对象、用户态加密和受限临时目录。网关借助预编译的开源 Rust 辅助程序 pcap2socks 处理链路层流量。任务对象绑定本程序创建的辅助进程，关闭时清理。软件不安装抓包驱动。
- `src/unix.rs` 实现 macOS 和 Linux 的 IPv4 网卡枚举、代理环境变量读取、网关进程管理和配置保存。带认证信息的出口仅在内存中存在。缺少本机版 pcap2socks 时，首次使用默认选择混合代理。网关需要单独准备 pcap2socks、libpcap 以及对应网卡的访问权限，详见使用说明。
- `ui/` 使用本地页面、Chart.js 和 Tabler Icons。侧栏默认仅显示图标，鼠标悬停或键盘焦点进入时展开，移出后收起。固定状态通过 Ctrl+B 或 ⌘B 切换并随配置保存。设置、帮助和出口表单使用居中模态框。Inter 提供拉丁字形和等宽数字，Noto Sans SC 字体文件仅保留本版界面用字。新增文本在缺字时按系统字体回退。

## 测试

在桌面平台执行 `cargo test --locked`。Python 3 标准库可运行本地传输测试。Linux 和 macOS 备用命令为 `cargo build --locked --example verify` 和 `python3 tests/transport.py`。Windows 可用以下命令。

```powershell
cargo test --locked
cargo build --locked --example verify
python tests\transport.py
```

传输测试用 Python 3 标准库在回环地址建立本地模拟代理。以下 Windows 可选检查依赖真实网络。请先结束旧版共享，确认本机有可用的私有网卡、Npcap 与本机 7890 混合代理，且 18917 测试端口空闲。它们会短暂启停测试网关及局域网入口，访问 www.apple.com、example.com、Steam 登录页、任天堂港区商品页、美区游戏页、Microsoft 和 DNS 服务。

```powershell
cargo test --locked -- --include-ignored --nocapture
$env:LIVE = "1"
python tests\transport.py
.\build.ps1 -DebugBuild
.\tests\run-ui.ps1
.\tests\run-ui.ps1 -Small
```

界面测试只在 debug 构建通过 `LINKSHARE_QA` 启用，自动执行 `tests/ui.js`。测试输出写入独立临时目录，使用模拟出口配置，运行时会短暂开启和停止网关。发布版本不含自动操作脚本。请另外在实际设备上测试网络兼容性与游戏服务。

## 捆绑组件

- Windows 版 pcap2socks 使用 [0.6.2 原版发行包](https://github.com/zhxie/pcap2socks/releases/tag/v0.6.2) 的 Windows 64 位可执行文件。源码见[此版本仓库](https://github.com/zhxie/pcap2socks/tree/v0.6.2)。该项目已归档。构建脚本校验该二进制的 SHA-256，运行时复制到临时目录并逐字节核对。Npcap 与 Packet.dll 不在包内。
- WebView2Loader.dll 来自 webview2-com-sys 随附的 Microsoft WebView2 SDK 1.0.3800.47 x64 文件。构建脚本校验其 SHA-256，发布文件与同版本 NuGet 包一致。
- 图标来自 @tabler/icons 3.34.1，图表来自 chart.js 4.5.1。字体使用 [Inter](https://github.com/rsms/inter) 拉丁可变字体和 [Noto Sans SC](https://github.com/google/fonts/tree/main/ofl/notosanssc) 简体中文可变字体子集，均为 SIL OFL 1.1。字体文件、图表和图标已内置在 ui 目录中，编译时无需 Node.js。
- 许可和版权声明在 `vendor` 目录。二次分发时请一并附带许可文件。运行本程序无需登录 Steam 或任天堂。
