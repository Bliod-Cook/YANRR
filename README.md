# Yanrr

自托管的个人 RSS 阅读器：Rust 服务端，加上 Web、桌面与移动客户端。

## 目录

- `server/`：Rust（Axum + SeaORM + PostgreSQL）API 服务，路由都在 `/api` 下，同时托管 Web 构建产物
- `cli/`：Rust 命令行客户端，使用同一套 MCP 工具和令牌
- `apps/desktop`：Electron 桌面端，其 Vite + React 渲染进程也是 Web 版
- `apps/mobile`：Expo（React Native）移动端
- `packages/internal`：客户端共用的组件、状态、数据库与工具（`@follow/*`）

## 部署

见 [docs/self-hosting.md](docs/self-hosting.md)。

## 命令行

从 [GitHub Releases](https://github.com/Bliod-Cook/YANRR/releases) 下载对应平台的 `yanrr-cli-<版本>-<系统>-<架构>` 压缩包，将解压出的 `yanrr`（Windows 为 `yanrr.exe`）放到 `PATH` 中。也可以在仓库根目录运行 `cargo install --locked --path cli` 从源码安装。CLI 与服务端的可执行文件同名，请分开存放。

在服务端的 `[mcp]` 下设置 `enabled = true`，或设置 `YANRR_MCP__ENABLED=true`。在「设置 → 集成 → MCP 服务」创建或复用令牌。运行 `yanrr auth login`，依次输入站点地址（也可粘贴完整的 `/api/mcp` 端点）和令牌。令牌输入不回显，验证成功后才保存。

```bash
yanrr auth login
yanrr auth status

yanrr --help
yanrr list-feeds
yanrr list-entries --unread-only --limit 10
yanrr search-entries "Rust" --json
yanrr get-entry 123
yanrr list-recent-reads
yanrr list-inboxes
yanrr add-to-inbox --inbox digest --title "日报" --content - < daily.md
yanrr update-inbox-entry 456 --revision 1 --title "日报修订版"
```

凭据以明文保存在用户配置目录下的 `yanrr-cli/.env`（Windows 为 `%APPDATA%\yanrr-cli\.env`，Linux 默认为 `~/.config/yanrr-cli/.env`）。`yanrr auth status` 离线显示端点和凭据来源。`yanrr auth logout` 只清除本地凭据，服务端令牌仍有效。脚本可同时设置 `YANRR_MCP_URL`（完整端点）和 `YANRR_MCP_TOKEN` 覆盖本地配置。

默认输出简易文本，管道和重定向也一样。文章列表中 `●` 表示未读，`○` 表示已读，`★` 表示已收藏。需要完整 JSON 的脚本请显式加 `--json`，可放在子命令前后。失败时向标准错误输出原因并以非零状态退出。

命令也接受 MCP 原名（如 `list_entries`）。用 `--cursor` 传回 `nextCursor` 翻页，用 `--offset` 传回 `nextOffset` 继续读取正文。编辑时使用 `get-entry` 或上次写入返回的 `revision`，省略的字段保持不变。

## 开发

```bash
# 服务端（需要 server/config.toml，参照 config.example.toml）
cd server && cargo run

# 客户端依赖；pnpm 会自动切换到 package.json 中固定的版本
pnpm install

# Web（在浏览器中运行桌面端渲染进程）
cd apps/desktop && pnpm run dev:web
# Electron
cd apps/desktop && pnpm run dev:electron
# 移动端
cd apps/mobile && pnpm run dev

# 构建 Web 版
pnpm run build:web
```

- 客户端检查（仓库根目录，按顺序）：`pnpm run typecheck` → `pnpm run lint:fix` → `pnpm run test`
- 服务端测试：在 `server/` 中运行 `cargo test`
- 命令行测试：在 `cli/` 中运行 `cargo test --locked`
- 应用图标：修改 `apps/desktop/layer/renderer/public/icon.svg` 后运行 `pnpm run icons:app`

## 许可与致谢

AGPL-3.0，见 [LICENSE](LICENSE)；`icons/mgc` 中的图标版权归 [MingCute](https://mgc.mingcute.com/) 所有，不得再分发。客户端派生自 [Folo](https://github.com/RSSNext/Folo)（git remote `upstream`）。
