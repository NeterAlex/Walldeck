# Walldeck Design System

本文件是 Walldeck 桌面端（Rust + `gpui-kit 1.2.0` + Windows 11 Fluent）的单一设计基线，遵循 **UI/UX Pro Max 2.0** 三层 Token 原则与 **GPUI Kit Design Guides**。

## 1. 层级与表面（Surfaces & Contrast）

- **装饰线与控件边界分离**：
  - `border`（低对比细线）：仅用于容器分割线、面板外框与卡片分隔。
  - `control_border`（`theme.colors.input`）：用于输入框、未选中筛选标签及描边控件边界，目标达到 WCAG 1.4.11 非文本对比度 `>= 3.0:1`。
- **文本对比度**：
  - 静态纯色及 **Mica / Mica Alt / Acrylic** 半透明材质在最坏桌面背景（纯白 / 纯黑）下，正文与次要文本 `muted` 均保持 `>= 4.5:1`。
  - 壁纸图片浮层徽标（`当前`、`锁屏`、收藏星标、分辨率角标）叠加纯白壁纸时，文本 `>= 4.5:1`，图标 `>= 3.0:1`。
- **深色预览浮层隔离**：因 `gpui-kit 1.2.0` 的 `Select` / `PopupMenu` 固定读取全局 `cx.theme()`（上游 #4246），始终保持深色的 `preview.rs` 浮层使用 `overlay_palette()` 自绘控件。

## 2. 字阶（Typography Scale — 5 档，全部经 `rem_px()`）

避免 `10 / 10.5 / 11 / 11.5 / 12.5` 等碎片化与半像素字号，保护 Windows 中文（CJK）清晰度：

| Token | 基准 px (16px rem) | 用途 |
| --- | ---: | --- |
| `FONT_CAPTION` | `12.0` | 辅助说明、元数据、徽标、键盘提示、分区小标题 |
| `FONT_BODY_SM` | `13.0` | 导航项、设置行标题、菜单、通知、常规按钮 |
| `FONT_BODY` | `14.0` | 品牌名、预览标题、弹窗正文 |
| `FONT_TITLE` | `16.0` | 页面/视图主标题、弹窗标题 |
| `FONT_PAGE_TITLE` | `18.0` | 设置页主标题 |

- 可比较数字（侧栏计数、预览页码 `1 / 24`、存储容量 `MB`）使用 `cx.theme().mono_font_family` 以保证等宽对齐。

## 3. 圆角与同心规则（Radii）

收敛至 4 档（嵌套元素遵循 `inner ≈ max(0, outer - gap)`）：

| Token | 值 | 用途 |
| --- | ---: | --- |
| `RADIUS_SM` | `6.0` | 小按钮、内嵌缩略图、Tooltip、快捷键提示 |
| `RADIUS_MD` | `8.0` | 输入框、分段控件外框、常规按钮、导航项、Banner |
| `RADIUS_LG` | `12.0` | 卡片、浮层（Popover）、设置分组卡片、对话框 |
| `RADIUS_FULL` | `999.0` | 仅用于圆点、圆形图标按钮、状态徽标与明确胶囊控件 |

## 4. 空间与布局基准（Spacing & Layout）

- `SIDEBAR_WIDTH_PX = 184.0`
- `TOPBAR_HEIGHT_PX = 48.0`（所有顶部锚定 Popover 统一从 `TOPBAR_HEIGHT_PX` 下方展开）
- 常用间距阶：`2 / 4 / 8 / 12 / 16 / 24`（`gap` 与 `padding` 优先使用 `rem_px` 或 GPUI rem helper；仅 `1px` 细线、窗口最小尺寸与运行时计算的像素值使用 `px()`）。
- 滚动条属于可滚动区域自身并贴近面板最右边缘，内容 padding 不得把滚动条内缩至视图内部。

## 5. 交互与组件契约

- **按钮语义**：
  - `primary`：仅用于决策区默认提交（如确认弹窗 OK、表单主要提交）。
  - `danger`：用于不可逆或高风险破坏性操作，与相邻正向操作保持视觉分隔线。
  - `outline` / `ghost`：常规可见操作 / 低强调工具栏操作。
- **外链语义**：打开外部 URL 必须使用 `gpui_kit::base::Link`（`Role::Link` + `pointing_hand` 光标 + 应用层 `open_external_url` 校验），普通命令按钮保持默认箭头光标。
- **破坏性操作**：
  - 不可逆操作（清理磁盘缓存）使用 `AlertDialog` 二次确认并说明影响范围与受保护对象。
  - 可逆操作（清空黑名单、移除本地目录、单条拉黑）支持 6 秒「撤销」Toast。
- **焦点与键盘**：
  - 所有 `BaseButton` 均接入 `focus_ring_visible`（预留 `border_1()` 避免聚焦抖动）。
  - 隐藏的 Hover-only 操作不得留在 Tab 焦点顺序中。
  - 任何模态/Popover 无论是按 `Esc` 还是点击遮罩关闭，都必须恢复此前焦点。
- **控件选型**：
  - 2–4 项可见互斥切换使用一体化分段控件（共享外框轮廓）；5 项及以上使用 `Select`。
- **图标与文案**：
  - 全部图标统一为 Lucide 风格（`stroke="currentColor" stroke-width="2"`），禁止混入硬编码 `#000000` 实心图标。
  - 统一简体中文术语：**「设为壁纸」**、**「设为锁屏」**、**「下载原图」**、**「收藏」**、**「拉黑」**、**「跨屏拼接」**；作者署名统一为 `"{author} · {provider}"`。
  - Tooltip 仅补充隐藏快捷键、图标含义或被截断信息，不为显而易见的文本按钮重复朗读标签。
