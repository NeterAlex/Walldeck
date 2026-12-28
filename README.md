<div align="center">
  <img src="assets/walldeck-32.png" width="32" height="32" alt="Walldeck" />
  <h1>Walldeck</h1>
  <p>Windows 11 原生静态壁纸管理工具，基于 Rust、gpui-kit 与 Win32 COM。</p>
  <p>
    <a href="#图源">图源</a> ·
    <a href="#设计细节">设计细节</a> ·
    <a href="#构建与运行">构建与运行</a> ·
    <a href="#配置与存储">配置与存储</a> ·
    <a href="#项目结构">项目结构</a>
  </p>
</div>

---

支持 Bing 每日、Wallhaven、Pexels、Unsplash 与本地目录浏览、多屏独立设置、定时轮换、系统深浅色联动和 DWM 窗口材质。关闭窗口后释放图形会话并驻留托盘。

## 图源

| 图源 | 认证 | 筛选与排序 | 说明 |
| --- | --- | --- | --- |
| **Bing 每日** | 免 Key | `zh-CN` 每日归档 | 默认拉取 UHD `3840×2160`，失败回退 `1920×1080` |
| **Wallhaven** | 可选 API Key | 默认按主屏分辨率 / 比例筛选；榜单 / 热门 / 最新 / 随机 | 无 Key 时强制 SFW（`purity=100`）；内置 45 次/分钟令牌桶与 `Retry-After` 退避 |
| **Pexels** | 需 API Key | 横屏，默认按主屏分辨率筛选，支持关键词搜索 | 悬浮显示摄影师署名与出处链接 |
| **Unsplash** | 需 Access Key | 横屏，默认按主屏分辨率筛选，支持关键词搜索 | 悬浮显示署名与带 UTM 参数的出处链接；应用时上报 `download_location` |
| **本地图库** | 无 | 横屏，默认按主屏分辨率筛选（`jpg` / `jpeg` / `png` / `webp`） | 仅读取图像文件头筛选尺寸（深度 ≤ 8，上限 5000 张） |

## 设计细节

- **COM 隔离与多显示器**：所有 `IDesktopWallpaper` 调用隔离在独立的 `COINIT_APARTMENTTHREADED` STA 线程，过滤已断开的幽灵显示器。多屏应用时弹出选择器，支持全部屏幕、指定显示器与跨屏拼接（`Span`）；适应模式支持填充、适应、居中、跨屏拼接。
- **驻留托盘与低占用**：关闭主窗口后清空 L1 纹理缓存，并将 GPUI 切换为 `Headless` 模式释放 D3D11 会话，保留托盘与定时任务。通过命名互斥量 `Local\Walldeck_SingleInstance_Mutex` 保持单实例，重复启动唤醒已有窗口；托盘窗口监听 `TaskbarCreated`，在 `explorer.exe` 重启后自动恢复图标。
- **自动轮换与全屏避让**：间隔可选 15 分钟 / 30 分钟 / 1 小时 / 4 小时 / 每日，来源支持任意图源或收藏夹。通过 `SHQueryUserNotificationState` 检测全屏游戏、忙碌或演示模式，自动延后 5 分钟。
- **系统外观与 DWM 材质**：通过 `RegNotifyChangeKeyValue` 零轮询监听 `AppsUseLightTheme`，界面同步深浅色并支持 Mica、Mica Alt、Acrylic（`DWMWA_SYSTEMBACKDROP_TYPE`）。开启「随系统深浅色切换壁纸」后，本地 / Bing / 收藏按 32×32 缩略图的 Rec. 709 平均亮度匹配（阈值 `0.48`），其余在线图源按深浅色关键词检索。
- **三级缓存**：L1 内存/显存纹理硬上限 `100 MiB`（LRU，淘汰时显式 `drop_image`）；L2 磁盘缩略图默认 `200 MB`（本地图缩放为宽度 ≤ 640 px 的 JPEG）；L3 原图目录默认 `1024 MB`，LRU 淘汰时自动保护当前壁纸与全部收藏。在线列表另设 7 分钟内存 TTL 缓存。
- **网络与容错**：独立单线程 Tokio 运行时，TLS 使用 Windows SChannel（`native-tls`），支持跟随系统代理、直连和自定义代理并可热重载。`config.toml` 与 `state.json` 采用原子写入，文件损坏时自动备份为 `*.bak` 并恢复默认值。

## 构建与运行

**环境要求**

- Windows 11（依赖 Win32 DWM 与 `IDesktopWallpaper`）
- 支持 Rust Edition 2024 的 MSVC 工具链

**编译与启动**

```powershell
cargo build --release
```

生成的可执行文件位于 `target\release\walldeck.exe`（Release 配置已启用 `opt-level = "s"`、`lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`、`panic = "abort"`）。也可直接运行：

```powershell
cargo run --release
```

右键托盘图标可执行：打开主窗口、下一张 / 上一张、收藏 / 取消收藏当前壁纸、拉黑并换下一张、暂停 / 恢复自动轮换、退出程序。开机自启开关位于设置页，写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Walldeck`。

## 配置与存储

漫游配置与本地缓存严格分离，分别位于 `%APPDATA%\Walldeck` 与 `%LOCALAPPDATA%\Walldeck`：

| 路径 | 用途 | 策略 |
| --- | --- | --- |
| `%APPDATA%\Walldeck\config.toml` | 应用设置、代理与 API Keys | 原子写入，损坏备份 `.bak` |
| `%APPDATA%\Walldeck\state.json` | 收藏、黑名单、当前壁纸与历史 | 历史保留最近 50 条 |
| `%LOCALAPPDATA%\Walldeck\cache\thumbs\` | L2 磁盘缩略图 | 默认 `200 MB`（`50–2048 MB`），LRU |
| `%LOCALAPPDATA%\Walldeck\wallpapers\` | L3 原图缓存 | 默认 `1024 MB`（`100–10240 MB`），保护当前与收藏 |
| `%LOCALAPPDATA%\Walldeck\logs\walldeck.log` | 滚动运行日志 | `2 MB × 5` 份 |

`config.toml` 默认值如下（省略字段时自动回退默认值）：

```toml
# 自动轮换
rotation_enabled = true
rotation_interval = "hour1"       # min15 | min30 | hour1 | hour4 | daily
rotation_source = "bing"          # bing | wallhaven | pexels | unsplash | favorites | local
skip_fullscreen = true
default_fit = "fill"              # fill | fit | center | span

# 缓存上限（MB）
thumb_cache_limit_mb = 200
original_cache_limit_mb = 1024

# 网络代理
proxy_mode = "system"             # system | direct | custom
custom_proxy_url = ""

# 图源配置（BYOK）
wallhaven_api_key = ""
wallhaven_sorting = "toplist"     # toplist | hot | date_added | random
wallhaven_purity = "100"          # 无 Key 时自动强制为 "100"（SFW）
pexels_api_key = ""
unsplash_access_key = ""
local_folder_paths = []

# 外观与系统
theme_mode = "system"             # system | light | dark
backdrop_mode = "none"            # none | mica | mica_alt | acrylic
sync_wallpaper_with_theme = false
light_wallpaper_keyword = ""      # 留空默认 "bright minimal daylight"
dark_wallpaper_keyword = ""       # 留空默认 "dark moody night"
autostart = false
```

## 项目结构

| Crate | 职责 |
| --- | --- |
| [`crates/app-platform`](crates/app-platform) | Win32 适配层：STA `IDesktopWallpaper`、幽灵显示器过滤、全屏检测、托盘、单实例、注册表主题监听与 DWM 材质 |
| [`crates/app-store`](crates/app-store) | 路径隔离、原子持久化、`config.toml` / `state.json` 模型与按大小滚动的日志写入器 |
| [`crates/app-core`](crates/app-core) | 独立 Tokio HTTP 运行时、各图源 Provider、令牌桶 / 退避 / TTL 缓存、轮换调度、亮度匹配与 L2/L3 磁盘缓存 |
| [`crates/app-ui`](crates/app-ui) | GPUI 主窗口、虚拟滚动图库、多屏选择器、设置页、L1 纹理缓存与托盘命令循环 |

## 诊断与测试

```powershell
# 查看 IDesktopWallpaper、幽灵显示器过滤、全屏与主题状态（可加 --set <path> 切换壁纸）
cargo run -p app-platform --example probe_monitors

# 运行单元测试、Provider 集成测试与无头 UI 测试
cargo test --workspace
```

## 许可证

MIT（见 [`Cargo.toml`](Cargo.toml)）。
