# CPR 数据工具箱

CPR 数据工具箱为 Codex Proxy RS 提供主动压缩、模型上游优先级、下游模型权限、模型 UA、批量定价和 API密钥导入。当前版本为 **3.3**（包内 `3.3.0`），要求 CPR 3.70.0 及以上支持 RPC v9 和 middleware v7 的 3.x 宿主。SDK 与打包 CLI 固定到 [CPR v3.70.0 的提交 `e110812f`](https://github.com/zyycn/codex-proxy-rs/commit/e110812fe1b6726459ce709ec11e7cb4f59c9643)。

**[CPR 3.70.0](https://github.com/zyycn/codex-proxy-rs/releases/tag/v3.70.0) 无法加载旧版工具箱。** 请在原实例切换到 3.3，确认下游模型权限等绑定生效后再恢复相关流量。[查看安装与回退步骤](docs/installation.md)

自 3.2 起已取消上游额度与分享、CC-Switch 用量导入、用量调整、用量统计及 Cline 接入。仍依赖这些功能的用户需保留兼容的旧宿主和工具箱 3.1，详见[功能变更](docs/releases/3.2.md)。

[下载 3.3 安装包](https://github.com/KazeLiu/cpr-data-toolkit/releases/tag/v3.3.0) · [查看升级说明](docs/releases/3.3.md)

阅读入口：

- `AGENTS.md`：已核对的接入合同、数据边界和验证约定
- `docs/usage-integration-plan.md`：0.6 原生用量接入、失败恢复及交付记录
- `docs/implementation-plan.md`：0.5 阶段的功能口径与发行记录
- `docs/requirements-discussion.md`：当前五项需求与已确定的功能边界
- `docs/initial-research.md`：固定源码基线与初次调研；其中候选功能以最新需求讨论为准
- `docs/write-capability-audit.md`：关键写入能力、源码证据、用量口径与恢复边界

## 功能标签页

- **主动压缩**默认关闭。在宿主启用 `attempt` 并限定到 Codex 的 API密钥，然后勾选目标上游并开启。估算达到 80 步或 90 个调用单元时，插件将返回给客户端的总用量提高到 200 万 Token。压缩由客户端决定，依赖返回用量的下游统计可能偏高。
- **API密钥导入**：解析 CCS 完整手动 SQL 导出，提取 Claude、Codex 和 Gemini 的名称、地址与API密钥，选择后通过宿主账号合同接入 OpenAI Responses 兼容上游，不按来源协议拦截。表格支持多选、跨页全选、复制 API，以及主动查看或复制隐藏的API密钥。相同地址与API密钥只接入一次，名称不同在弹窗中选择；更新已有账号使用精确凭据版本
- **模型批量定价**：读取、同步和批量维护 CPR 全局价目；社区价目支持关键词与模型 ID 过滤，缓存价格缺失或留空按零处理，输入与输出价格必填。「同步历史费用」按选定时间和 Provider 补全缺失费用或覆盖该范围原生请求的 Token 估算费用
- **模型UA定制**：忽略大小写，按顺序使用第一条命中的启用规则覆盖 `User-Agent`；可选配套 `originator`、`version`，未填写的头不变更，未命中不改写。预览和规则验证用绿／红色块显示结果；请求改写日志展示时间、模型、命中规则及替换前后 UA
- **模型上游优先级**：按完整模型名称查询同一 Provider 下的上游，拖拽或使用上移／下移设置首选与备用顺序；最近请求对照插件选择与最终上游，查看首选／备用是否匹配
- **下游模型权限**按 API密钥设置白名单，过滤下游模型列表和模型详情，未授权模型请求返回 403，未启用限制时保持宿主原有权限

## 配置下游模型权限

打开「下游模型权限」，选择API密钥，开启「限制模型」，勾选允许的下游模型后保存。在宿主启用插件的 `request` 绑定，API密钥范围留空或包含目标API密钥，账号范围留空，失败策略选择「拒绝请求」。白名单按下游模型 ID 精确匹配、区分大小写，不扩大宿主的分组权限；启用后白名单为空表示全部禁止。详细边界见 [下游模型权限](docs/key-model-access.md)

## 设置模型上游优先级

例如 A、B 都提供 `gpt-5.4`，在「模型上游优先级」点击「新增规则」，选择它们所属的 Provider，输入 `gpt-5.4`，点击「获取同名模型上游」。将 A 拖到第一位、B 放在第二位，保存规则后，在宿主为本插件启用 `scheduler`（账号调度）绑定，并选择需要生效的API密钥范围。空绑定范围表示全局；绑定建议采用失败时拒绝的策略，避免规则读取失败后改用原生调度

规则只在同一 Provider 内按完整上游模型 ID 精确匹配，区分大小写，不按显示名称、关键词或公开别名合并模型。列表也提供上移／下移按钮，第一位为首选，其余依次备用。输入模型时读取各账号模型目录，缺少或过期缓存时宿主可能查询上游；不发送推理请求。查询最多并发四个账号，整体期限 25 秒，单账号响应最多 1 MiB；单项失败会列出账号和原因。编辑已有规则时，查询未匹配或目录失败的旧账号保留原位置，新匹配账号追加到末尾

实际请求由宿主先按API密钥权限、模型黑白名单、账号状态和本次请求范围产生候选。插件只从当前可用候选中按顺序选择；首选繁忙、冷却或其他原因不可用时可选择后续账号。所有已排序账号都不可用时，交回宿主使用其他合法候选或原有等待逻辑，未列入顺序的新账号默认仍可备用。若不希望 B 承接此模型，请在「账号管理」中将该模型加入黑名单，而不是从优先级列表移除

连接失败后的换号仍受宿主重试预算和安全重放规则限制；原生续写要求的固定账号不能被本功能绕过，不对已经输出的流无条件重发。未配置、停用或删除规则的模型沿用宿主原有调度。规则使用账号 ID 关联，名称只用于展示；账号改名不影响顺序，删除或停用后不会强行调用。最多 100 条规则，每条最多 1000 个账号，配置整体不超过 240 KiB，保存和删除均通过私有状态版本比较避免覆盖并发修改

### 查看最近请求

在宿主为本插件启用 `observer` 的 `request_completed` 绑定，范围覆盖需要查看的请求。发送模型请求后，在「模型上游优先级 → 最近请求」点击「刷新日志」

表格分别显示每次尝试的插件选择、宿主完成事件中的最终上游、请求结果和尝试次数。「首选匹配」「备用匹配」表示最终上游与插件最后一次选择一致；交回原生调度、未命中规则、选择不一致或未发出请求会单独标注。只有调度记录、尚未收到完成事件时显示「等待完成观测」，不据此判断请求实际走向

日志在插件进程内存保留最近 200 条请求，每页 25 条，每条最多保留最近 32 次选择，可主动清空，重启后清空。同一次尝试的容量重选只保留最后决定。完成事件为有界实时投递，丢失时可能持续显示等待，不能作为完整历史账本；可按时间和请求模型名称对照宿主记录。内部关联 ID 保留，但页面不展示。日志不保存凭据、请求正文或上游错误正文

多节点部署时，最近请求和 UA 日志只显示当前插件进程收到的记录。

## 配置模型 UA

安装并启用插件后，在 CPR 为本插件启用 `middleware` 的 `outbound` 绑定，建议限定到个人反代使用的API密钥。把本插件放在出站链最外层，使其返回时应用的头不再被外层插件覆盖。空绑定范围表示全局；原有 `request` 绑定仍用于下游模型权限，不再负责 UA。

1. 打开「模型UA定制」，新增 `grok`、`gemini` 等包含规则并填写实际 UA
2. 将更具体的规则放在前面，保存后新请求使用新规则
3. 「匹配预览」检查当前编辑，「规则验证」选择API密钥并读取可见模型，检查已保存规则
4. 从客户端发送真实模型请求，再点击「请求改写日志」的「刷新日志」，检查是否进入插件以及使用了哪条规则

规则验证共用正式出站头规则进行试算，**不调用真实推理接口**。它不覆盖真实入口鉴权、宿主绑定筛选、账号选择、模型路由映射、默认画像组装和最终网络传输；模拟基准 UA 可选，留空时不推测宿主 UA。实际 HTTP 及 WebSocket opening 头在目标宿主确认。

### 用日志定位 UA 未生效

日志只记录实际进入 outbound 的出站准备，每次重试分别记录。规则按出站模型匹配，区分「已命中」「未命中」「模型缺失」「规则读取失败」；准备失败时标注失败，改写后显示「未形成出站请求」。时间按浏览器本地时区显示，配套头变化时展示 `originator`、`version`，不展示请求 ID。

改写前来自宿主已经完成账号画像和默认头生成的出站请求。插件在内部出站链返回后应用 UA 并记录结果。若还有其他外层出站插件，它们仍可能再次修改。无日志时检查 outbound 绑定及其账号、模型、API密钥范围。

日志在插件进程内存保留最近 200 条，每页 25 条，可主动清空，重启后清空。只保存模型、请求关联 ID、规则及三个身份头，不保存 Authorization、Cookie、请求正文或API密钥；每个身份头最多采集 4096 字节，超出会标注「日志截断」，实际请求头不受日志截断影响。

## 导入来源与保存结果

1. 选择 CCS 完整 SQL 导出，在「API密钥导入」表格查看来源名称、应用和 API 地址
2. 点击 API 后的复制按钮可复制完整地址；API密钥默认隐藏，点击眼睛查看，再次点击隐藏，旁边的复制按钮可直接复制API密钥
3. 勾选来源或点击「全选」，再点击「一键接入 OpenAI Responses 兼容上游」；全选包含所有页，超过 100 个上游时按批顺序处理
4. 相同 API 与API密钥合并为一个上游，名称不同时在弹窗中选择；若匹配多个 CPR 账号，选择要更新的具体账号后确认接入

使用 CCS 的完整手动 SQL 导出，不使用云同步导出。当前适配 schema 20；未声明版本的导出须通过兼容结构检查。文件上限 64 MiB，按 256 KiB 分块上传；原始文件、临时 SQLite 库和解析结果只在后端内存暂存，闲置 15 分钟后清理，重启即清空。最多同时保留两个上传和两个解析来源，可点击「清理来源」提前释放。

0.3 补充 SQLite 创建索引所需的 `Reindex` 授权，仅限隔离内存库的 `main`；完整导出中的正常索引不再被该项白名单误拦，外部文件、附加数据库、扩展及其他未允许操作仍被拒绝。

预览只返回API密钥是否存在，主动查看或复制时才通过私有管理路由读取明文；管理响应禁用缓存，明文不写入日志或浏览器持久存储，隐藏、离开标签、重新预览、清理来源或完成接入后释放。接入直接使用来源地址，不改 API 路径或验证上游协议；缺少有效地址或API密钥的来源在表格中显示原因，OAuth 登录材料不能作为API密钥导入。

保存结果逐项显示；账号保存与来源映射不是同一事务，结果未知时停止后续项，先在宿主核对再重新预览，不自动重复创建。多个宿主账号匹配同组连接时必须选择具体宿主账号，其他账号不会被删除。

## 筛选社区价目与历史费用选项

在「models.dev 社区价目」输入名称、模型 ID 或价格关键词，也可在「社区模型 ID」表头输入包含条件，点击「筛选」或按 Enter 应用。两项条件同时生效，忽略大小写，在整个选定来源中过滤后再分页；翻页保持已应用的条件，点击「清空筛选」恢复目录。

社区价目按钮右侧的「价格同步」打开历史费用同步弹窗，使用一个日期时间范围组件选择起止日期与分钟，按本机时区解释、结束时间不含。选择 Provider 后，默认「只补全缺失费用」，已有 0 费用不视为缺失；另可选择覆盖范围内全部历史费用。每页扫描 50 条，只将能确定的 Token 估算费用写回；无法计价、缺少必要用量或包含图像的项显示跳过原因。覆盖会替换原费用并清除原计价快照，工具等附加费用不参与试算，API密钥预算不变。CCS 导入的聚合贡献不参与费用重算。

可暂停后续页并继续当前范围。响应未确认时停止，不自动重发；继续时重新核对当前页，已确认数量不含未知结果。页面重载后需要重新选择范围，补全模式会保留已经写回的费用。

## 构建与打包入口

需要 Node.js 24 或更高、pnpm 12.6.0、Rust 1.99.1，以及宿主目标的 Rust target 和链接工具。前端 `@codex-proxy/ui` 使用官方 Release 的固定 0.8.0 安装包，编译产物已包含在依赖中，不再安装 Git 源码或执行 UI 库准备脚本。

`CodexProxyUI({ themePrefix: 'cp' })` 同时生成页面主题前缀元数据和匹配的 CSS 变量。源码样式使用 UI 库的 `--z-*` 变量及 `*-z-*` utility，构建后变量转换为 `--cp-*`，由宿主主题桥注入，不自行生成固定明暗主题。

构建前确认宿主 target；开发电脑为 Windows 不代表宿主也是 Windows。

```powershell
pnpm --dir web install --frozen-lockfile
pnpm --dir web build
$target = Read-Host 'CPR 宿主的 Rust target'
cargo build --release --locked --target $target
```

打包 CLI 与 SDK 使用同一固定提交：

```powershell
cargo install --locked --git https://github.com/zyycn/codex-proxy-rs.git --rev e110812fe1b6726459ce709ec11e7cb4f59c9643 codex-proxy-plugin-cli --root .tools/plugin-cli-v3.70.0
.tools/plugin-cli-v3.70.0/bin/cpr-plugin package --manifest plugin.json --binary "target/$target/release/cpr-data-toolkit" --target $target --resource-map web=web/dist --output-dir dist
```

该版本 CLI 支持 `x86_64-unknown-linux-gnu`、`aarch64-unknown-linux-gnu` 和 `aarch64-apple-darwin`，没有 Windows 原生包目标。资源映射将 `web/dist` 中的三个页面文件放入包内 `web/`，输出包位于 `dist/`。详见[固定版本打包合同](https://github.com/zyycn/codex-proxy-rs/blob/e110812fe1b6726459ce709ec11e7cb4f59c9643/backend/apps/plugin-cli/README.md)。

### 本机 Windows 交叉构建

本机使用项目内 Node 24.21.0、pnpm 12.6.0、cargo-zigbuild 0.23.4、Zig 0.14.1，以及 Rust 1.99.1 的 ARM64、x86_64 Linux target。按上节命令安装固定版本的打包 CLI 后，从项目根目录执行：

```powershell
$env:Path = "$PWD/.tools/node-v24.21.0-win-x64;$PWD/.tools/cargo-zigbuild-0.23.4/bin;$env:Path"
.tools/node-v24.21.0-win-x64/node.exe .tools/pnpm/node_modules/pnpm/bin/pnpm.mjs --dir web build
$env:CARGO_ZIGBUILD_ZIG_PATH = "$PWD/.tools/zig-pypi/ziglang/zig.exe"
$env:CARGO_ZIGBUILD_CACHE_DIR = "$PWD/.tools/zig-cache"
$target = 'x86_64-unknown-linux-gnu'
cargo +1.99.1 zigbuild --release --locked --target "${target}.2.17"
.tools/plugin-cli-v3.70.0/bin/cpr-plugin.exe package --manifest plugin.json --binary "target/$target/release/cpr-data-toolkit" --target $target --resource-map web=web/dist --output-dir dist
```

构建 Linux ARM64 时将 `$target` 改为 `aarch64-unknown-linux-gnu`。提交依赖锁文件，保留固定下载地址与包完整性记录。

### 交付与版本递增

发行目标为 Linux x86_64、Linux ARM64 和 macOS ARM64。每个平台的 ZIP 内含原生 `.tar.gz`、官方 CLI 生成的 `.sha256` 和 `INSTALL.md`。解压后在 CPR 插件管理页上传 `.tar.gz`，详见[安装说明](docs/installation.md)。

以后每次交付新包增加 `0.1`；打包前同步 `plugin.json`、`Cargo.toml`、`web/package.json` 和 Cargo 锁文件中的本项目版本。失败修复及同一次打包重试不重复递增，约定见 `AGENTS.md`。

多平台构建使用 `.github/workflows/package.yml`，在 GitHub Actions 手动运行「Build release packages」，选择待发布提交所在分支。工作流只构建产物，不自动发布；前端资源构建一次后供三个平台使用，Rust、SDK、CLI 和构建工具版本固定，Linux 使用 glibc 2.17 目标。下载对应构建产物后，通过 GitHub CLI 将安装包附到 Release。

实际发行物和已验证平台以对应 Release 附件与说明为准。RPC v9 握手、实例切换和真实上游链路仍需在目标宿主验收。

## 鸣谢

感谢 [venenosix24](https://linux.do/u/venenosix24) 提供 Cline 账号，支持本项目完成部分 Cline 功能的测试与验证。
