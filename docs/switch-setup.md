# Switch 打不开 Steam 登录页，怎么用电脑共享网络？

如果《以撒的结合》的存档同步界面能打开，点 Steam 登录却一直加载，可以用 LinkShare 让主机走同一局域网内电脑的网络。工具免费使用，不提供代理节点，也不会读取、修改或上传游戏存档。游戏、网络服务和账号由你自己准备。

**先看游戏里有没有跨平台存档同步入口。** 如果没有，先核对游戏版本和更新。LinkShare 无法给游戏增加同步功能。上传或下载前先备份能备份的进度，确认哪台设备的存档要保留。看到覆盖提示时，请核对账号、存档槽位、时间和传输方向，拿不准就取消。

## 1. 在电脑上下载

打开 [最新版本](https://github.com/longaadream/LinkShare/releases/latest)，展开 **Assets**。请选择对应系统的 LinkShare 文件。GitHub 自动提供的 Source code 供开发者使用。

| 电脑 | 下载与启动 | 网关模式的条件 |
| --- | --- | --- |
| Windows x64 | 解压 Windows-x64.zip，保留同目录 DLL，双击 LinkShare.exe | [WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/)和可用的 [Npcap](https://npcap.com/#download)。缺少 Npcap 时可从官网安装，保留 [WinPcap API 兼容选项](https://npcap.com/guide/npcap-users-guide.html) |
| Mac，Apple 芯片或 Intel | macOS 12 起，解压 macOS-Universal.zip，把整个 LinkShare.app 拖入「应用程序」 | 通用包带有网关组件。需允许访问本地网络，当前用户还需要网卡抓包权限。可参考 [Wireshark 的 ChmodBPF 说明](https://www.wireshark.org/docs/wsug_html_chunked/ChBuildInstallOSXInstall.html)了解权限要求 |
| Linux x64 | 解压 Linux-x64.tar.gz，进入 LinkShare 目录运行 `./linkshare` | 以 Ubuntu 24.04 为构建环境。需要 GTK 3、WebKitGTK 4.1、libpcap、本机版 pcap2socks 和网卡访问权限 |

Windows 版未签名。Mac 版只有临时签名，未经 Apple 公证。请确认下载来源，核对发布页的 SHA-256，阅读 [Apple 关于安全打开应用的说明](https://support.apple.com/zh-cn/102445)。请勿关闭系统安全功能或以 root 身份启动整个应用。

## 2. 验证电脑的网络

1. 主机和电脑连接同一个可信家庭网络。电脑可以接网线，主机连 Wi-Fi。避开访客 Wi-Fi 和启用设备隔离的网络。
2. 保持电脑上的网络客户端运行。LinkShare 里先试「自动识别」。若使用系统级 VPN 或 TUN，选「电脑网络」。如果代理只在某个软件里生效，可以「添加出口」，填写该软件实际提供的 SOCKS5 或 HTTP(S) 代理地址和端口。
3. 「局域网网卡」选择连接家庭路由器的 WLAN 或以太网。Mac 上按网卡的局域网地址确认，避开虚拟网卡。
4. 点「检测网络」右边的箭头，选 **Steam 登录页**。先确认 HTTPS 和 DNS 都能收到正常响应。也可以选 Nintendo eShop 港区商品页交叉验证。响应耗时包含握手时间，与游戏延迟不同。

## 3. 让 Switch 接入

先在电脑选 **网关模式 → 开始共享**。本教程使用网关模式，主机上的「代理服务器」保持关闭。

打开主机的「设置 → 互联网 → 互联网设置」，选当前网络，进入「更改设置」。先拍照留存原配置，再按下面的对应关系填写。菜单名称可能随系统语言和版本变化。

| Switch 上的设置 | 在 LinkShare 首页找什么 |
| --- | --- |
| IP 地址设置 | 选择手动 |
| IP 地址 | 「设备接入」里的 IP 地址。别把电脑网卡的地址填在这里 |
| 子网掩码 | 子网掩码 |
| 网关 | 网关 |
| DNS 设置 | 选择手动 |
| 首选 DNS、备用 DNS | 对应的两行 DNS |
| 代理服务器 | 关闭 |

每个人的参数可能不同。请照自己的首页填写，别直接抄视频里的数字。主机要求每段三位数字时，在首页打开「三位显示」。不用修改路由器和电脑本身的 IP。

保存后重新连接，在主机上测试网络，再回游戏打开 Steam 登录页。可同时看 LinkShare 的实时流量和「接入设备」。如果流量一直为零，先检查电脑网卡、主机手填参数、访客网络和设备隔离。

## 4. 在游戏里完成同步

只有在游戏或 Steam 官方授权页面里操作账号。LinkShare 不需要 Steam 密码、验证码或登录二维码。电脑的检测通过，只能说明出口能访问对应网页。请在主机上实际验证登录，并按游戏提示确认保存进度的一端和要接收进度的一端。

**用完后**，先把主机的 IP 和 DNS 恢复为之前的设置。原来是自动获取的，就把两项都改回自动。确认主机重新连上网络，再点电脑上的「停止共享」。如果先关了电脑导致断网，同样把主机网络设置改回原值。

更多上游协议、UDP 限制、多台设备和排障说明见[完整使用说明](../使用说明.txt)。
