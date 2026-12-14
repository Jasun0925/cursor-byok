<div align="center">

# Cursor BYOK

Run Cursor's Agent on your own model APIs — tool calls, subagents, Skills, and MCP included.

[中文说明](./README-CN.md) · [Download](https://github.com/Jasun0925/cursor-byok/releases/latest) · [Releases](https://github.com/Jasun0925/cursor-byok/releases) · [Issues](https://github.com/Jasun0925/cursor-byok/issues)

[![Release](https://img.shields.io/github/v/release/Jasun0925/cursor-byok?style=flat-square)](https://github.com/Jasun0925/cursor-byok/releases/latest)
[![CI](https://github.com/Jasun0925/cursor-byok/actions/workflows/ci.yml/badge.svg)](https://github.com/Jasun0925/cursor-byok/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](./LICENSE)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey?style=flat-square)](https://github.com/Jasun0925/cursor-byok/releases/latest)

</div>

## What it is

Cursor BYOK is a desktop app that runs a local gateway next to Cursor. Cursor keeps doing what it does — editing files, running the terminal, showing diffs — while every Agent turn is answered by a model you configure instead of Cursor's own.

```text
Cursor ──Agent request──► Cursor BYOK (local) ──► your model API
  ▲                            │                   OpenAI Responses / Chat Completions
  │                            │                   Anthropic Messages / CLIProxyAPI
  └──── text, tool calls ◄─────┘
        Cursor runs the tools, the results continue the turn
```

This repository is a maintained fork of the archived [leookun/cursor-byok](https://github.com/leookun/cursor-byok). Installers, in-app updates, and issues for this line all come from here.

> Cursor BYOK is free and open source and is not affiliated with Cursor. Your model provider may charge for API usage.

## Features

- **Your own models** — any OpenAI Responses, OpenAI Chat Completions, or Anthropic Messages endpoint, with your own key, model ID, context window, output limit, reasoning effort, headers, and extra parameters.
- **The full Agent** — tool calls, subagents, Skills, MCP, multi-turn conversations, Remote SSH, and automatic context compaction.
- **Prompt cache friendly** — requests keep a stable prefix, and automatic compaction reuses the cached conversation when it still fits.
- **Cursor's controls work** — the model picker's reasoning effort, context size, and Fast are passed to the model; subagents follow the parent conversation's choice.
- **CLIProxyAPI built in** — start `cli-proxy-api` from the app, watch its output, and open its management page (see [below](#cliproxyapi)).
- **Visibility** — an overview and per-call history with status, time to first token, speed, tokens, cache hits, and errors; optional token prices per model.
- **Model management** — presets, model discovery, batch add, duplicate, reorder, batch test, and JSON export/import.
- **Plugins and local API** — built-in plugins for other model accounts, and an optional local API that lets other apps on this computer use your configured models.
- **Desktop** — macOS, Windows, and Linux, with a tray icon and signed in-app updates.

## Install

Download from the [latest release](https://github.com/Jasun0925/cursor-byok/releases/latest):

| Platform | File |
| --- | --- |
| macOS · Apple Silicon | `Cursor.BYOK_<version>_aarch64.app.tar.gz` — extract and move to Applications |
| macOS · Intel | `Cursor.BYOK_<version>_x64.app.tar.gz` — extract and move to Applications |
| Windows · x64 | `Cursor.BYOK_<version>_x64-setup.exe`, or `cursor-byok-<version>-windows-amd64.zip` (portable) |
| Linux · x64 | `.AppImage` (make it executable), `.deb`, or `.rpm` |

`.sig` files and `latest.json`, `portable-latest.json`, `update.json` are used by the updater; you don't need to download them.

## Quick start

1. Open Cursor BYOK and go to **Models → Cursor**. Click **Enable Cursor takeover** and allow the certificate install when asked.
2. Add a model: pick the **Model type** and **Request protocol** that match your endpoint, fill in **Server address**, **API Key**, and **Model name**, then **Save and test**.
3. Quit Cursor completely and start it again. Keep Cursor BYOK running.
4. In Cursor, start a new Agent conversation and pick your model. (**Auto** still uses Cursor's own models.)
5. Ask it to read a file or run a harmless command to confirm tool calls work.

After a Cursor update breaks the connection, enable takeover again and restart Cursor.

## Configuring a model

| Your endpoint ends in | Model type → Request protocol |
| --- | --- |
| `/v1/responses` | OpenAI → Responses API |
| `/v1/chat/completions` | OpenAI → Chat Completions API |
| `/v1/messages` | Anthropic → Messages API |

- **Server address** — a base URL; the standard path for the protocol is appended. Tick **Use complete request URL** if your provider uses a different path.
- **Model name** is what the API receives; **Display name** is only the label in Cursor.
- **Context window** and **maximum output** — set them to the model's real limits. The context window also decides when automatic compaction starts.
- **Reasoning effort** — used when Cursor doesn't send one, and it is the level Cursor's picker selects by default for this model.
- A passing text test doesn't prove streaming tool calls work. Try a tool call once.

## CLIProxyAPI

[CLIProxyAPI](https://github.com/router-for-me/CLIProxyAPI) is a local proxy that exposes the accounts you add to it through OpenAI- and Anthropic-compatible APIs. Cursor BYOK can run it for you.

```text
Cursor ──► Cursor BYOK ──► CLIProxyAPI (127.0.0.1:8317) ──► model services
```

1. **System settings → Show CLIProxyAPI**, then open the **CLIProxyAPI** page.
2. **Choose directory** (the folder containing `cli-proxy-api` and its `config.yaml`) and click **Start**. It keeps running while the app is in the tray and stops when you quit the app. Accounts and models are managed on CLIProxyAPI's own **Management page**.
3. Add a model in Cursor BYOK with Server address `http://127.0.0.1:8317`, one of the keys in CLIProxyAPI's `access.api-keys` as the API Key, and the protocol that matches the model.

Recommendations:

- Set `server.host: "127.0.0.1"` in CLIProxyAPI's `config.yaml` so only this computer can use it, then restart it.
- CLIProxyAPI may rename tools on the way to the model; when a model replies with a shortened alias (for example `banner_Read`), Cursor BYOK maps it back to the tool it offered.
- When every account is cooling down, CLIProxyAPI answers with a long `reset after …`. Cursor BYOK reports it right away instead of retrying.

## Remote SSH

To use a BYOK model in an Agent on a Remote SSH host, set `cursorAgentHost.remoteInferenceRoute` to `always` in that host's remote settings and reload the window. The app's **SSH** guide walks through it; details are in [docs/remote-ssh.md](./docs/remote-ssh.md).

## Data

All data lives in your home directory and survives app updates and reinstalls.

| System | Directory |
| --- | --- |
| macOS / Linux | `~/.cursor-byok-v3/` |
| Windows | `%USERPROFILE%\.cursor-byok-v3\` |

```text
.cursor-byok-v3/
├── cursor-byok.db   # models, settings, conversations, call history
├── ca/              # local CA certificate and private key
├── plugins/         # installed plugins and their data
└── logs/            # daily logs
```

Quit Cursor BYOK (including the tray icon) before copying this folder. Backups contain your API keys and the CA private key. **System settings** can clean up unused conversation data and reclaim space. Run only one instance per database.

## TAB completion

Tab completion is separate from Agent models. Choose it under **System settings → TAB settings**:

| Mode | Uses |
| --- | --- |
| Use public service | a shared public TAB service |
| Direct | Cursor's official TAB for your Cursor account |
| Custom | a TAB address you enter |

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Your model isn't in Cursor's picker | Takeover is on, the model is enabled, Cursor was fully restarted, and the conversation is new. |
| Test passes but Agent tools fail | The protocol supports streaming tool calls; the error is in **Call history**. |
| 401 / 403 | API key, endpoint, model permission, or plugin login. |
| 429 | Provider quota. With CLIProxyAPI, `reset after …` tells you when it frees up. |
| A Fast request is refused | The provider may charge separately for its fast tier or not offer it for this model; turn Fast off. |
| Data missing after an upgrade | Same OS user and data folder, and you opened the updated app. |
| TAB fails while Agent works | TAB mode, the TAB service, and the official account's quota. |

## Build from source

Requires Rust stable, Node.js 22 with npm, Make, and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/).

```bash
git clone https://github.com/Jasun0925/cursor-byok.git
cd cursor-byok
npm --prefix apps/desktop ci
make build-desktop
```

| Platform | Output |
| --- | --- |
| macOS | `target/release/bundle/macos/Cursor BYOK.app` — drag it into Applications with Finder |
| Windows | `target/release/bundle/nsis/*-setup.exe` |
| Linux | `.deb`, `.rpm`, `.AppImage` under `target/release/bundle/` |

Quit the installed app (including the tray) before replacing it. A local build is signed with a local key in `.tauri/` (ignored by Git); an in-app update later replaces it with the published build. If another Mac says a copied app is damaged, run `xattr -dr com.apple.quarantine "/Applications/Cursor BYOK.app"`.

```bash
make dev-desktop   # desktop app in development mode
make dev-web       # local server and web UI
make check         # formatting, Clippy, tests, frontend checks
make build-server  # standalone server
make build-docker  # Docker image
```

```text
cursor-byok/
├── apps/desktop/        # React UI and Tauri desktop shell
├── server/              # gateway: Cursor protocol, Agent runtime, model providers, SQLite
├── crates/semble-core/  # local code indexing and search
├── protocols/cursor/    # Cursor protobuf definitions
└── .github/workflows/   # CI and desktop releases
```

## Version history

| Version | Highlights |
| --- | --- |
| [v2.1.1](https://github.com/Jasun0925/cursor-byok/releases/tag/v2.1.1) | Cursor's default effort follows the model's configured effort, so subagents no longer show High. Fast reaches Anthropic Messages models (`speed: "fast"`). Shortened tool aliases from CLIProxyAPI are mapped back. |
| [v2.1.0](https://github.com/Jasun0925/cursor-byok/releases/tag/v2.1.0) | Compaction reuses the prompt cache. Subagents inherit the parent's effort and context. Anthropic Messages accepts tools with union schemas. Long rate limits fail at once. WebFetch `limit` on the first fetch. |
| [v2.0.0](https://github.com/Jasun0925/cursor-byok/releases/tag/v2.0.0) | Saved history is never rewritten for missing tool results. Compaction no longer stops at 30 seconds and falls back to the full history. Shorter git status in context. |
| [v1.0.24](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.24) | Upstream v1.2.4: batched compaction, per-model context windows, usage estimates, HTTP/2, model export/import, token prices, system theme. |
| [v1.0.23](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.23) | Messages from Cursor 3.29+ (`data_binary`). |
| [v1.0.22](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.22) | Storage cleanup; built-in plugins renew OAuth credentials. |
| [v1.0.21](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.21) | CLIProxyAPI page; minimize to tray. |
| [v1.0.20](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.20) | Tool images carry to the next turn; Review lists edited files after reload. |
| [v1.0.19](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.19) | Fixes `Cursor message is missing image`. |
| [v1.0.18](https://github.com/Jasun0925/cursor-byok/releases/tag/v1.0.18) | First release of this fork; fixes `ConversationStateStructure.summary` / `ThirtyTwoBit`. |

Full notes for each version are on the [Releases](https://github.com/Jasun0925/cursor-byok/releases) page.

## Feedback

Open an [issue](https://github.com/Jasun0925/cursor-byok/issues) with your OS, Cursor version, Cursor BYOK version, protocol, the steps, and the error with secrets removed. Don't include API keys or private conversations.

Thanks to [leookun](https://github.com/leookun) and the [upstream contributors](https://github.com/leookun/cursor-byok/graphs/contributors). [MIT License](./LICENSE).
