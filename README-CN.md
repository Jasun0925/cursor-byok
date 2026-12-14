<div align="center">

# Cursor BYOK

让 Cursor 的 Agent 使用你自己的模型 API，工具调用、子 agent、Skills 和 MCP 照常可用。

[English](./README.md) · [下载](https://github.com/Jasun0925/cursor-byok/releases/latest) · [版本记录](https://github.com/Jasun0925/cursor-byok/releases) · [问题反馈](https://github.com/Jasun0925/cursor-byok/issues)

[![Release](https://img.shields.io/github/v/release/Jasun0925/cursor-byok?style=flat-square)](https://github.com/Jasun0925/cursor-byok/releases/latest)
[![CI](https://github.com/Jasun0925/cursor-byok/actions/workflows/ci.yml/badge.svg)](https://github.com/Jasun0925/cursor-byok/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](./LICENSE)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey?style=flat-square)](https://github.com/Jasun0925/cursor-byok/releases/latest)

</div>

## 这是什么

Cursor BYOK 是一个桌面应用，在 Cursor 旁边运行一个本地网关。Cursor 照常改文件、跑终端、显示改动，而 Agent 的每一轮回答都由你配置的模型给出，不再使用 Cursor 自己的模型。

```text
Cursor ──Agent 请求──► Cursor BYOK（本机）──► 你的模型 API
  ▲                          │                 OpenAI Responses / Chat Completions
  │                          │                 Anthropic Messages / CLIProxyAPI
  └──── 文字、工具调用 ◄──────┘
        Cursor 执行工具，结果继续这一轮对话
```

本仓库是已归档的 [leookun/cursor-byok](https://github.com/leookun/cursor-byok) 的持续维护版本。安装包、应用内更新和问题反馈都使用本仓库。

> Cursor BYOK 免费开源，与 Cursor 官方无隶属关系。模型服务商可能按用量收费。

## 功能

- **使用自己的模型**：任何 OpenAI Responses、OpenAI Chat Completions 或 Anthropic Messages 接口都可以接入，自行设置密钥、模型名、上下文窗口、输出上限、推理强度、请求头和额外参数。
- **完整的 Agent**：工具调用、子 agent、Skills、MCP、多轮对话、Remote SSH，以及上下文自动压缩。
- **对提示缓存友好**：请求保持稳定的前缀；自动压缩在放得下时会复用已缓存的对话。
- **Cursor 的选项照常生效**：模型选择器里的推理强度、上下文大小和 Fast 都会传给模型；子 agent 沿用主对话的选择。
- **内置 CLIProxyAPI**：在应用里启动 `cli-proxy-api`、查看输出、打开它的管理页面（见[下文](#cliproxyapi)）。
- **用量可查**：数据概览和逐次调用记录，包括状态、首字时间、生成速度、token 数、缓存命中和错误；可以按模型设置 token 单价。
- **模型管理**：预设、获取模型列表、批量添加、复制、排序、批量测试，以及 JSON 导出和导入。
- **插件和外部 API**：内置插件可以接入其他模型账号；可选开启外部 API，让本机其他应用使用已配置的模型。
- **桌面端**：支持 macOS、Windows 和 Linux，有托盘图标和带签名的应用内更新。

## 安装

从[最新版本](https://github.com/Jasun0925/cursor-byok/releases/latest)下载：

| 平台 | 文件 |
| --- | --- |
| macOS · Apple 芯片 | `Cursor.BYOK_<版本>_aarch64.app.tar.gz`，解压后拖进"应用程序" |
| macOS · Intel | `Cursor.BYOK_<版本>_x64.app.tar.gz`，解压后拖进"应用程序" |
| Windows · x64 | `Cursor.BYOK_<版本>_x64-setup.exe`，或便携版 `cursor-byok-<版本>-windows-amd64.zip` |
| Linux · x64 | `.AppImage`（需加可执行权限）、`.deb` 或 `.rpm` |

`.sig` 文件以及 `latest.json`、`portable-latest.json`、`update.json` 供自动更新使用，不需要下载。

## 快速开始

1. 打开 Cursor BYOK，进入 **模型配置 → Cursor**，点击 **开启接管Cursor**，按提示授权安装证书。
2. 添加模型：选择与接口匹配的 **模型类型** 和 **请求协议**，填写 **服务器地址**、**API Key** 和 **模型名称**，点击 **保存并测试**。
3. 完全退出 Cursor 再重新打开，Cursor BYOK 保持运行。
4. 在 Cursor 里新建 Agent 对话，选择你的模型（**Auto** 仍然使用 Cursor 自己的模型）。
5. 让它读一个文件或运行一条无副作用的命令，确认工具调用正常。

Cursor 更新后如果连不上，重新开启接管并重启 Cursor。

## 配置模型

| 接口地址结尾 | 模型类型 → 请求协议 |
| --- | --- |
| `/v1/responses` | OpenAI → Responses API |
| `/v1/chat/completions` | OpenAI → Chat Completions API |
| `/v1/messages` | Anthropic → Messages API |

- **服务器地址**：填基础地址即可，会按协议自动补上标准路径。如果服务商的路径不同，勾选 **使用完整请求地址**。
- **模型名称** 是发给接口的名字；**显示名称** 只是 Cursor 里看到的标签。
- **上下文窗口** 和 **最大输出**：按模型的真实上限填写。上下文窗口也决定何时开始自动压缩。
- **推理强度**：Cursor 没有指定时使用它；它也是 Cursor 选择器里这个模型默认选中的档位。
- 文本测试通过不代表流式工具调用一定正常，建议实际试一次工具调用。

## CLIProxyAPI

[CLIProxyAPI](https://github.com/router-for-me/CLIProxyAPI) 是一个本地代理，可以把你添加的账号以兼容 OpenAI 和 Anthropic 的接口提供出来。Cursor BYOK 可以直接帮你运行它。

```text
Cursor ──► Cursor BYOK ──► CLIProxyAPI（127.0.0.1:8317）──► 模型服务
```

1. 在 **系统设置** 打开 **显示 CLIProxyAPI**，然后进入侧边栏的 **CLIProxyAPI** 页面。
2. **选择目录**（放有 `cli-proxy-api` 和 `config.yaml` 的文件夹），点击 **启动**。应用最小化到托盘时它继续运行，退出应用时一并停止。账号和模型在 CLIProxyAPI 自己的 **管理页面** 里管理。
3. 在 Cursor BYOK 添加模型：服务器地址填 `http://127.0.0.1:8317`，API Key 填 CLIProxyAPI 配置里 `access.api-keys` 中的一个，请求协议按模型选择。

建议：

- 在 CLIProxyAPI 的 `config.yaml` 里设置 `server.host: "127.0.0.1"`，只允许本机访问，改完重启它。
- CLIProxyAPI 可能会给发往模型的工具改名；模型回复缩短后的别名（如 `banner_Read`）时，Cursor BYOK 会自动对应回原工具。
- 所有账号都在冷却时，CLIProxyAPI 会返回较长的 `reset after …`，Cursor BYOK 会直接报告，不再反复重试。

## Remote SSH

在 Remote SSH 主机上让 Agent 使用 BYOK 模型：在该主机的远程设置里把 `cursorAgentHost.remoteInferenceRoute` 设为 `always`，然后重载窗口。应用里的 **SSH** 指南有完整步骤，详见 [docs/remote-ssh.md](./docs/remote-ssh.md)。

## 数据

所有数据都在用户目录下，升级或重装应用不会丢失。

| 系统 | 目录 |
| --- | --- |
| macOS / Linux | `~/.cursor-byok-v3/` |
| Windows | `%USERPROFILE%\.cursor-byok-v3\` |

```text
.cursor-byok-v3/
├── cursor-byok.db   # 模型、设置、对话和调用记录
├── ca/              # 本地 CA 证书和私钥
├── plugins/         # 已安装的插件及其数据
└── logs/            # 按天记录的日志
```

复制这个目录前先完全退出 Cursor BYOK（包括托盘图标）。备份里包含 API Key 和 CA 私钥，请妥善保管。**系统设置** 可以清理不再使用的会话数据并回收空间。同一个数据库只运行一个实例。

## TAB 补全

TAB 补全与 Agent 模型相互独立，在 **系统设置 → TAB 设置** 中选择：

| 模式 | 使用 |
| --- | --- |
| 使用公益服务 | 共享的公益 TAB 服务 |
| 直连 | 当前 Cursor 账号的官方 TAB |
| 自定义 | 你填写的 TAB 地址 |

## 常见问题

| 现象 | 检查 |
| --- | --- |
| Cursor 的模型列表里没有你的模型 | 接管已开启、模型已启用、Cursor 已完全重启，并且是新对话 |
| 测试通过，但 Agent 工具调用失败 | 所选协议是否支持流式工具调用；错误详情在 **调用详细** 里 |
| 401 / 403 | API Key、接口地址、模型权限或插件登录状态 |
| 429 | 服务商额度。通过 CLIProxyAPI 时，`reset after …` 说明了多久后恢复 |
| Fast 请求被拒绝 | 服务商的快速档可能单独计费，或该模型不支持；关掉 Fast |
| 升级后数据不见了 | 是否同一个系统用户、同一个数据目录，打开的是否是新版应用 |
| Agent 正常但 TAB 不工作 | TAB 模式、TAB 服务是否可用，以及官方账号额度 |

## 从源码构建

需要 Rust stable、Node.js 22 和 npm、Make，以及对应平台的 [Tauri 2 依赖](https://v2.tauri.app/start/prerequisites/)。

```bash
git clone https://github.com/Jasun0925/cursor-byok.git
cd cursor-byok
npm --prefix apps/desktop ci
make build-desktop
```

| 平台 | 产物 |
| --- | --- |
| macOS | `target/release/bundle/macos/Cursor BYOK.app`，用访达拖进"应用程序" |
| Windows | `target/release/bundle/nsis/*-setup.exe` |
| Linux | `target/release/bundle/` 下的 `.deb`、`.rpm`、`.AppImage` |

替换已安装的应用前先退出它（包括托盘）。本地构建使用 `.tauri/` 里的本地密钥签名（已被 Git 忽略）；之后的应用内更新会换成正式发布的版本。如果另一台 Mac 提示复制过去的应用已损坏，运行 `xattr -dr com.apple.quarantine "/Applications/Cursor BYOK.app"`。

```bash
make dev-desktop   # 开发模式运行桌面应用
make dev-web       # 本地服务和网页界面
make check         # 格式、Clippy、测试和前端检查
make build-server  # 独立服务端
make build-docker  # Docker 镜像
```

```text
cursor-byok/
├── apps/desktop/        # React 界面和 Tauri 桌面外壳
├── server/              # 网关：Cursor 协议、Agent 运行时、模型接口适配、SQLite
├── crates/semble-core/  # 本地代码索引和搜索
├── protocols/cursor/    # Cursor protobuf 定义
└── .github/workflows/   # CI 和桌面版发布
```

## 版本记录

| 版本 | 主要变化 |
| --- | --- |
| [v2.1.1](https://github.com/Jasun0925/cursor-byok/releases/tag/v2.1.1) | Cursor 中的默认档位跟随模型配置的推理强度，子 agent 不再显示 High。Anthropic Messages 模型的 Fast 真正生效（`speed: "fast"`）。CLIProxyAPI 缩短的工具别名会自动对应回原工具。 |
| [v2.1.0](https://github.com/Jasun0925/cursor-byok/releases/tag/v2.1.0) | 自动压缩复用提示缓存。子 agent 沿用主对话的推理强度和上下文。Anthropic Messages 支持参数定义含联合类型的工具。长时间限流立即报错。WebFetch 首次抓取即可用 `limit`。 |
| [v2.0.0](https://github.com/Jasun0925/cursor-byok/releases/tag/v2.0.0) | 缺少结果的工具调用不再改写已保存的历史。自动压缩不再被 30 秒限制打断，失败时用完整历史继续。精简上下文中的 git status。 |
| [v1.0.24](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.24) | 合并上游 v1.2.4：分批压缩、按模型设置上下文窗口、用量估算、HTTP/2、模型导出导入、token 单价、跟随系统深浅色。 |
| [v1.0.23](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.23) | 支持 Cursor 3.29 起的 `data_binary` 消息。 |
| [v1.0.22](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.22) | 存储清理；内置插件自动续期 OAuth 凭据。 |
| [v1.0.21](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.21) | CLIProxyAPI 页面；最小化到托盘。 |
| [v1.0.20](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.20) | 工具读到的图片下一轮仍可用；重载后 Review 仍能列出改动的文件。 |
| [v1.0.19](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.19) | 修复 `Cursor message is missing image`。 |
| [v1.0.18](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.18) | 本仓库首个版本；修复 `ConversationStateStructure.summary` / `ThirtyTwoBit`。 |

每个版本的完整说明见 [Releases](https://github.com/Jasun0925/cursor-byok/releases) 页面。

## 反馈

请在 [Issues](https://github.com/Jasun0925/cursor-byok/issues) 中附上操作系统、Cursor 版本、Cursor BYOK 版本、使用的协议、操作步骤和去掉敏感信息的报错。不要贴 API Key 或私密对话。

感谢 [leookun](https://github.com/leookun) 和[上游贡献者](https://github.com/leookun/cursor-byok/graphs/contributors)。基于 [MIT 许可证](./LICENSE) 发布。
