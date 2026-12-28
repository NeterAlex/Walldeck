# 项目开发指令：Windows 11 极速轻量桌面壁纸软件（Rust + GPUI Kit）

> **致 Gemini Helium / Antigravity 智能体**：
> 请作为一名资深 Rust 系统架构师与 Windows 桌面客户端专家，严格按照本文档的架构约束、功能规格与分阶段执行协议，完成本项目的设计、编码、测试与体积/性能优化。
> 在编写任何业务代码之前，请先执行 **Stage 0** 并输出完整的架构与实施计划（`implementation_plan.md`）供我确认。

---

## 1. 项目定位与核心目标

我们要构建一款**专为 Windows 11 打造的纯静态桌面壁纸软件**，采用**简洁高效的单进程架构**，核心追求是**启动迅速、交互流畅、低资源开销、小安装包体积**。

### 核心非功能性指标
1. **内存与资源管控（单进程务实原则）**：
   * 采用单进程架构，不拆分子进程以降低 IPC 与生命周期复杂度。
   * 关闭主窗口最小化至系统托盘时，必须**销毁 GPUI Window、释放渲染纹理并清空 L1 内存图片缓存**。考虑到 Windows 11 下显卡用户态 D3D11 驱动与字体系统常驻特性，不强制死守 15 MB 内存红线，但要求**关闭窗口后内存出现明显回落、静默期占用尽可能低（参考区间 20~50 MB 视显卡驱动而定），且反复开关窗口绝无内存与显存句柄泄漏**。
2. **启动与唤醒速度**：冷启动或从托盘重新唤起主窗口需在 **毫秒级（< 200ms）** 完成。
3. **二进制体积**：Release 构建后的单可执行文件体积力争控制在 **5 MB ~ 12 MB** 区间（禁止使用 UPX 等加壳工具，防止触发 Windows Defender 误报）。
4. **严格业务边界**：**仅面向静态桌面壁纸**。严禁引入任何视频解码器、WebView、CEF 或动态壁纸（`WorkerW` 注入）相关代码。

---

## 2. 技术栈与依赖裁剪规范

### 2.1 核心技术选型
* **开发语言**：Rust（最新稳定版，**Rust 2024 Edition**）
* **UI 框架**：明确采用 **`longbridge/gpui-kit`（v1.x）**（注意：严禁混淆为 `iamnbutler/gpuikit`）。
  * **严禁**在 `Cargo.toml` 中直接单独引入 `gpui` crate，统一通过 `gpui-kit` 的 re-export 与后端 feature（如 `gpui-fast` / `gpui-pre` 及 `component` 等，以 Stage 0 实查为准）进行集成，避免依赖冲突或重复编译。
* **Windows 原生交互**：微软官方 `windows` crate（按需精确开启 features，禁止全量引入）
* **系统托盘**：轻量级托盘方案（如 `tray-icon` 或直接基于 Win32 `Shell_NotifyIconW` 封装）
* **网络层**：`reqwest`（**强制 `default-features = false`**），仅按白名单启用所需 features：
  * 启用 `native-tls`（复用 Windows 系统自带 SChannel，禁止静态链接 OpenSSL）、`json`、`stream`，以及对应版本的系统代理支持 feature（确保关闭默认 features 后依然支持跟随 Windows 系统代理，具体 feature 名在 Stage 0 核验）。
  * 若依赖 `tokio`，仅开启 `rt`、`net`、`time`、`macros` 最小集。
* **图像解码**：`image` crate（**强制 `default-features = false`**，仅开启 `jpeg`、`png`、`webp` 三个常用格式）
* **本地持久化**：配置使用 `toml` + `serde`，收藏/历史/黑名单使用轻量 `JSON` 或纯 Rust 的 `redb`（**禁止引入 SQLite 等 C/C++ 编译依赖**）
* **轻量日志**：引入轻量日志方案（如 `tracing` + `tracing-subscriber` 搭配限额滚动文件日志，或极简自定义日志写入），用于排查后台自动换图、COM 调用及网络代理异常。

### 2.2 激进体积与 Windows 构建管控规则
* **精简内置资源**：关闭 `gpui-kit` 默认自带的全量图标资产 feature（如 `assets`），改为通过自定义 `AssetSource` 加载软件实际用到的十余个精简内联 SVG 图标。
* **隐藏控制台窗口**：可执行入口文件必须在 Release 模式下添加 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`，杜绝启动时弹出黑色控制台窗口。
* **执行器复用**：优先复用 GPUI 内置的 `BackgroundExecutor` 执行磁盘 I/O 与图片解码任务，避免线程模型重叠浪费内存。
* **Release 编译优化**：根 `Cargo.toml` 必须配置以下参数：

```toml
[profile.release]
opt-level = "s"       # 优先控制体积，若解码性能明显下降可对比评估 "z" 与 "3"
lto = "fat"
codegen-units = 1
strip = "symbols"
panic = "abort"
```

---

## 3. 系统架构与 Cargo Workspace 设计

采用 Cargo Workspace 将项目划分为职责清晰的 4 个核心模块，确保**平台接口解耦、数据源可扩展、UI 窗口可随时销毁重建**：

```text
wallpaper-app/
├── Cargo.toml                 # Workspace 根配置与统一依赖管理
├── crates/
│   ├── app-platform/          # Windows 11 原生系统适配层
│   ├── app-store/             # 轻量化配置、历史记录、日志与磁盘缓存路径管理
│   ├── app-core/              # Provider 抽象、限流器、三级缓存与定时调度
│   └── app-ui/                # 基于 gpui-kit 的 GUI 表现层与单进程主入口
└── assets/                    # 精简 SVG 图标与托盘 .ico 文件
```

### 各模块核心职责与设计红线

#### 1. `app-platform`（Windows 11 原生适配层）
* **多屏壁纸接口与 STA 线程隔离（关键红线）**：
  * 使用 `IDesktopWallpaper` COM 接口（**禁止使用老旧的 `SystemParametersInfoW`**）。
  * **强制 COM STA 隔离**：`IDesktopWallpaper` 为 Shell COM 接口，**严禁**直接在多线程池（如 `tokio` 或 `BackgroundExecutor`）上调用。必须在 `app-platform` 内封装一个独立的专用 **STA 工作线程**（显式调用 `CoInitializeEx(COINIT_APARTMENTTHREADED)`），通过消息通道（`mpsc` / `oneshot`）对外暴露线程安全的异步/同步 API，避免 `RPC_E_CHANGED_MODE` 错误与死锁。
  * **过滤离线/幽灵显示器**：调用 `GetMonitorDevicePathAt` 枚举显示器后，必须配合 `GetMonitorRECT`（或同类活动状态校验）过滤掉已断开的历史显示器，仅返回当前在线活动屏幕的 ID、物理分辨率与宽高比。
  * 支持按指定显示器 ID 单独设置壁纸、全部显示器统一设置、跨屏拼接（`DWPOS_SPAN`）以及适应模式（`Fill` / `Fit` / `Center`）。
* **全屏与免打扰检测**：调用 `SHQueryUserNotificationState`，当处于全屏游戏或演示模式（`QUNS_RUNNING_D3D_FULL_SCREEN` / `QUNS_BUSY`）时返回避让信号，顺延自动换图。
* **系统单实例锁**：使用 Win32 Named Mutex 确保同时仅运行一个后台实例；二次启动时通过命名事件或窗口消息唤醒已有实例的主窗口。
* **Win11 视觉与主题联动**：
  * 封装 `DwmSetWindowAttribute` 尝试开启 Mica（云母）或 Acrylic 背景材质。
  * 读取/监听注册表 `AppsUseLightTheme` 状态，支持跟随系统深浅色切换界面主题与壁纸色系偏好。

#### 2. `app-core`（核心业务与缓存管线）
* **`WallpaperProvider` 插件化抽象**：定义统一异步 Trait（包含 `id()`、`name()`、`fetch_featured()`、`search(query)`、`resolve_download_url()`、`on_applied()` 等方法）。
* **内置三个零服务端（Zero-Backend）默认源**：
  1. **Bing 每日壁纸**：拉取微软公开 JSON 接口，自动解析 UHD（`3840x2160`）原图，作为零配置默认首页与兜底源。
  2. **Wallhaven API (v1)**：桌面主力源。支持自动传入当前主屏的最小分辨率（`atleast`）与宽高比（`ratios`，如 `16x9`、`21x9`）；默认 SFW 免 Key 检索，支持用户在设置中填写 **BYOK（自带 API Key）** 解锁收藏夹与高级过滤。
  3. **本地文件夹源**：递归扫描用户指定的本地壁纸目录，支持按文件分辨率过滤掉非横屏或低清图片。
* **客户端级限流与降级**：针对 Wallhaven 45 次/分钟限流，在 Provider 内实现令牌桶限流与 `429` 指数退避，并对相同查询条件的列表结果做 5~10 分钟缓存。
* **三级缓存管线**：
  1. **L1 内存 LRU**：仅存放当前窗口活跃的解码后缩略图（硬上限 80~120 MB），**主窗口关闭时立即清空释放**。
  2. **L2 磁盘缩略图缓存**：持久化压缩缩略图，默认上限 200 MB，按 LRU 自动淘汰。
  3. **L3 原图落地目录**：仅在应用或收藏时下载高分辨率原图；非收藏的历史原图受磁盘看门狗（默认上限 1 GB）自动清理。

#### 3. `app-store`（配置、目录规范与状态持久化）
* **严格遵循 Windows 目录隔离规范**：
  * **漫游数据（`%APPDATA%\<AppName>\`）**：存放 `config.toml`（轮换频率、缓存上限、代理设置、BYOK Keys、开机自启开关、主题偏好）与 `state.json`（收藏列表、最近 50 条应用历史与黑名单壁纸 ID）。
  * **本地数据（`%LOCALAPPDATA%\<AppName>\`）**：存放 `cache/thumbs/`（L2 缩略图缓存）、`wallpapers/`（L3 原图与历史落地目录）及 `logs/`（滚动错误日志，保留最近 3~5 个文件且单文件限额，防止无限膨胀）。
* 配置与状态读写需采用原子写入（先写临时文件再 `rename`），防止异常断电导致配置损坏。

#### 4. `app-ui`（GPUI Kit 表现层与核心生命周期）
* **无窗口后台常驻机制**：
  * 在 Stage 0 核验 `gpui-kit` 在 Windows 上保持无窗口常驻消息循环的最佳方式（确保关闭最后一个主窗口时不退出应用，并能稳定响应系统托盘菜单与二次启动唤醒信号）。
  * 用户关闭主窗口时，**销毁 GPUI Window 实例并清空 L1 内存缓存**；点击托盘图标或“打开主窗口”时重建 Window 并从 L2 本地缓存秒级恢复画廊视图。
* **虚拟滚动网格（Virtualized Grid）**：壁纸画廊必须采用虚拟化列表/网格渲染，只解码并上传当前视口及上下缓冲区的纹理，防止长列表滚动导致显存与内存持续上涨。
* **容错与离线体验**：首次启动或断网/代理异常时，画廊需展示清晰的非阻塞错误提示与“重试 / 打开设置配置代理 / 切换本地图库”快捷入口，严禁白屏或静默卡死。

---

## 4. 功能规格清单

### Phase 1：MVP 核心功能（必须完整实现并验收）
1. **显示器感知与智能筛选**：启动自动读取在线主屏/各屏分辨率与宽高比；浏览在线源时默认过滤掉低于屏幕分辨率或比例严重不符的竖图。
2. **极简桌面壁纸画廊**：
   * 侧边栏/顶部标签切换：`Bing 每日`、`Wallhaven`、`本地图库`、`我的收藏`、`历史记录`、`设置`。
   * 固定 `16:9`（或跟随当前目标屏幕比例）的壁纸卡片网格；悬停显示分辨率角标（如 `4K` / `2K` / `UWQHD`）以及快捷操作（一键应用、收藏、拉黑）。
3. **多屏应用交互**：
   * 单显示器环境点击卡片“应用”直接下载原图并生效。
   * 多显示器环境弹出轻量选择器：`设为全部屏幕` / `设为显示器 1 / 2 ...` / `跨屏拼接 (Span)`。
4. **定时自动轮换与历史回退**：
   * 支持设定轮换间隔（15m / 30m / 1h / 4h / 每日）与轮换来源（Bing / Wallhaven 热门 / 收藏夹 / 本地目录）。
   * 换图前自动执行全屏检测避让。
   * 支持“切回上一张”以及“拉黑当前壁纸并立即换下一张”。
5. **高效率系统托盘菜单**：
   * `打开主窗口`、`下一张壁纸`、`上一张壁纸`、`收藏当前壁纸`、`拉黑并换下一张`、`暂停/恢复自动轮换`、`退出程序`。
6. **设置面板**：
   * 磁盘缓存占用展示与一键清理、缓存容量上限滑块、Wallhaven BYOK API Key 配置、开机自启（写入当前用户注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`）、网络代理（默认跟随系统代理，支持自定义代理地址）、打开日志目录按钮。

### Phase 2：Windows 11 体验增强（MVP 稳定后迭代）
* 接入 Windows 11 系统 Mica / Acrylic 窗口材质。
* 系统深浅色模式联动自动切换对应亮度/色系壁纸。
* 可选扩展 Pexels / Unsplash（严格采用 BYOK 模式，遵循归属署名与下载事件上报规范）。

---

## 5. Gemini Helium + Antigravity 分阶段执行协议

为了避免 API 幻觉（尤其是 `gpui-kit` 和 `windows` crate 的版本差异）以及架构漂移，请严格按以下 5 个阶段推进，**每完成一个阶段请停下来汇报进展与验证结果**：

### Stage 0：环境核验与详细设计（严禁盲写代码）
1. 检查本地 Rust 工具链（确认支持 2024 Edition）与 Windows 11 构建环境。
2. 初始化 Workspace 骨架并引入 `longbridge/gpui-kit`、`windows`、`reqwest` 等核心依赖，验证 feature 组合可正常编译。
3. **API 与机制真实性校验**：通过查阅本地 Cargo 缓存源码或 `cargo doc`，明确确认：
   * 当前版本 `gpui-kit` 的窗口创建/销毁 API、自定义 `AssetSource` 写法、图片纹理加载方式、异步调度器、虚拟列表组件签名以及无头测试 API（如 `gpui_kit::test` / `TestWindowExt` 等）。
   * 单进程下 GPUI 事件循环与系统托盘无窗口常驻的协作方式。
   * `reqwest` 关闭 `default-features` 后启用 `native-tls` 与系统代理的精确 feature 名称。
4. 输出详细的 `implementation_plan.md`，明确模块接口签名、STA 线程封装设计、目录布局与数据流图。

### Stage 1：平台层与持久化层落地 (`app-platform` + `app-store`)
1. 实现基于独立 STA 线程的 `IDesktopWallpaper` 安全 Rust 封装（含离线显示器过滤）、全屏检测、单实例锁、注册表自启读写。
2. 实现基于 `%APPDATA%` / `%LOCALAPPDATA%` 隔离的配置/状态原子持久化与滚动日志初始化。
3. 编写单元测试及独立 CLI 验证示例，实机验证在线多显示器信息读取、过滤幽灵屏与壁纸切换无误。

### Stage 2：核心层与数据源实现 (`app-core`)
1. 实现 `WallpaperProvider` Trait 以及 Bing、Wallhaven、LocalFolder 三个数据源。
2. 实现令牌桶限流器、三级缓存管线、磁盘配额清理与自动轮换调度器。
3. 编写异步集成测试，验证 Bing/Wallhaven 数据拉取、系统代理透传、缓存命中及 429 降级逻辑。

### Stage 3：UI 表现层与托盘生命周期整合 (`app-ui`)
1. 实现单进程后台常驻主循环与系统托盘菜单。
2. 基于 `gpui-kit` 构建画廊主窗口、虚拟滚动网格、多屏应用弹窗、离线错误态提示与设置页。
3. **自动化无头 UI 测试（Agent 自测必做）**：利用 `gpui-kit` / GPUI 提供的无头测试能力编写集成测试，自动验证主视图渲染、标签页切换、空态/错误态展示及多屏弹窗状态切换。
4. **生命周期与内存稳定性验证**：提供清晰的实机验证步骤并协助排查，确保反复执行“打开窗口 -> 浏览加载大量缩略图 -> 关闭窗口回托盘 -> 再次打开窗口”时，关闭窗口后 L1 缓存与渲染资源正确释放、内存明显回落、无泄漏与崩溃。

### Stage 4：性能调优与体积审计
1. 执行 `cargo build --release`，确认无控制台黑框弹出并记录最终 `.exe` 大小。
2. 使用体积分析工具（如 `cargo bloat --release --crates`）排查异常膨胀的依赖并裁剪冗余 features。
3. 提供完整的测试报告与验收清单结果。

---

## 6. 最终验收标准（Definition of Done）

* [ ] `cargo check --workspace`、`cargo clippy --workspace` 与 `cargo test --workspace`（含无头 UI 集成测试）全部通过，零错误、无明显警告。
* [ ] Release 构建为无控制台黑框的单可执行文件，体积符合预期（5~12 MB 区间），未依赖外部 DLL 或 WebView 运行时。
* [ ] 关闭主窗口后仅托盘常驻，L1 缓存与窗口资源可靠释放；反复打开/关闭窗口 10 次以上无内存持续上涨、无 D3D11 句柄泄漏或崩溃。
* [ ] 多显示器环境下通过 STA 线程稳定工作，可过滤断开的幽灵屏、准确识别在线屏幕分辨率并分别设置不同壁纸。
* [ ] Bing 每日壁纸与 Wallhaven 均可正常浏览、自动按屏幕比例筛选、下载原图并应用；断网或代理异常时有友好提示，快速翻页不触发 UI 卡顿。
* [ ] 托盘菜单的“下一张 / 上一张 / 收藏 / 拉黑 / 打开窗口 / 退出”全部工作正常，且后台异常均有滚动文件日志可查。

---

**现在，请从 Stage 0 开始执行：检查工具链、核验 `longbridge/gpui-kit`、`windows` 与 `reqwest` 的最新可用版本及接口细节，并提交 `implementation_plan.md`。**