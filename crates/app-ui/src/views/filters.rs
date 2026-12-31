use std::path::PathBuf;

use app_domain::{
    AspectFilter, CollectionSortMode, ColorSwatch, LocalSortMode, OrientationFilter,
    ResolutionTier, UnsplashOrder, WallhavenTopRange,
};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px,
    rgba,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab, ui_tooltip, ui_tooltip_text};

const ONLINE_INSPIRATION_TAGS: &[&str] = &[
    "minimal",
    "nature",
    "space",
    "cyberpunk",
    "dark",
    "mountain",
    "ocean",
    "architecture",
    "anime",
];

const ANIME_INSPIRATION_TAGS: &[&str] = &[
    "scenery", "sky", "sunset", "night", "city", "forest", "ocean", "clouds", "minimal", "original",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollectionSourceFilter {
    #[default]
    All,
    Bing,
    Wallhaven,
    Pexels,
    Unsplash,
    Konachan,
    Local,
}

impl CollectionSourceFilter {
    pub const ALL: &'static [Self] = &[
        Self::All,
        Self::Bing,
        Self::Wallhaven,
        Self::Pexels,
        Self::Unsplash,
        Self::Konachan,
        Self::Local,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Bing => "Bing",
            Self::Wallhaven => "Wallhaven",
            Self::Pexels => "Pexels",
            Self::Unsplash => "Unsplash",
            Self::Konachan => "Konachan",
            Self::Local => "本地",
        }
    }

    pub fn matches(self, provider_id: &str) -> bool {
        match self {
            Self::All => true,
            Self::Bing => provider_id == "bing" || provider_id == "bing-archive",
            Self::Wallhaven => provider_id == "wallhaven",
            Self::Pexels => provider_id == "pexels",
            Self::Unsplash => provider_id == "unsplash",
            Self::Konachan => provider_id == "konachan",
            Self::Local => provider_id == "local",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilterChipKind {
    Resolution,
    Aspect,
    Categories,
    TopRange,
    Color,
    Orientation,
    UnsplashOrder,
    LocalFolder,
    LocalSort,
    CollectionSource,
    CollectionSort,
}

#[derive(Debug, Clone)]
pub(crate) struct TabFilterState {
    pub wh_resolution: ResolutionTier,
    pub wh_aspect: AspectFilter,
    pub wh_categories: String,
    pub wh_top_range: WallhavenTopRange,
    pub wh_color: Option<ColorSwatch>,

    pub px_resolution: ResolutionTier,
    pub px_orientation: OrientationFilter,
    pub px_color: Option<ColorSwatch>,

    pub us_resolution: ResolutionTier,
    pub us_orientation: OrientationFilter,
    pub us_color: Option<ColorSwatch>,
    pub us_order: UnsplashOrder,

    pub kc_resolution: ResolutionTier,
    pub kc_orientation: OrientationFilter,

    pub local_resolution: ResolutionTier,
    pub local_orientation: OrientationFilter,
    pub local_folder: Option<PathBuf>,
    pub local_sort: LocalSortMode,

    pub fav_source: CollectionSourceFilter,
    pub fav_resolution: ResolutionTier,
    pub fav_sort: CollectionSortMode,

    pub hist_source: CollectionSourceFilter,
    pub hist_resolution: ResolutionTier,
    pub hist_sort: CollectionSortMode,
}

impl Default for TabFilterState {
    fn default() -> Self {
        Self {
            wh_resolution: ResolutionTier::MatchPrimary,
            wh_aspect: AspectFilter::Primary,
            wh_categories: "111".to_string(),
            wh_top_range: WallhavenTopRange::Month1,
            wh_color: None,
            px_resolution: ResolutionTier::MatchPrimary,
            px_orientation: OrientationFilter::Landscape,
            px_color: None,
            us_resolution: ResolutionTier::MatchPrimary,
            us_orientation: OrientationFilter::Landscape,
            us_color: None,
            us_order: UnsplashOrder::Relevant,
            kc_resolution: ResolutionTier::MatchPrimary,
            kc_orientation: OrientationFilter::Landscape,
            local_resolution: ResolutionTier::MatchPrimary,
            local_orientation: OrientationFilter::Landscape,
            local_folder: None,
            local_sort: LocalSortMode::Newest,
            fav_source: CollectionSourceFilter::All,
            fav_resolution: ResolutionTier::Any,
            fav_sort: CollectionSortMode::Recent,
            hist_source: CollectionSourceFilter::All,
            hist_resolution: ResolutionTier::Any,
            hist_sort: CollectionSortMode::Recent,
        }
    }
}

impl TabFilterState {
    pub fn active_count(&self, tab: NavTab, wh_is_toplist: bool) -> usize {
        match tab {
            NavTab::Wallhaven => {
                usize::from(self.wh_resolution != ResolutionTier::MatchPrimary)
                    + usize::from(self.wh_aspect != AspectFilter::Primary)
                    + usize::from(self.wh_categories != "111")
                    + usize::from(wh_is_toplist && self.wh_top_range != WallhavenTopRange::Month1)
                    + usize::from(self.wh_color.is_some())
            }
            NavTab::Pexels => {
                usize::from(self.px_resolution != ResolutionTier::MatchPrimary)
                    + usize::from(self.px_orientation != OrientationFilter::Landscape)
                    + usize::from(self.px_color.is_some())
            }
            NavTab::Unsplash => {
                usize::from(self.us_resolution != ResolutionTier::MatchPrimary)
                    + usize::from(self.us_orientation != OrientationFilter::Landscape)
                    + usize::from(self.us_color.is_some())
                    + usize::from(self.us_order != UnsplashOrder::Relevant)
            }
            NavTab::Konachan => {
                usize::from(self.kc_resolution != ResolutionTier::MatchPrimary)
                    + usize::from(self.kc_orientation != OrientationFilter::Landscape)
            }
            NavTab::Local => {
                usize::from(self.local_resolution != ResolutionTier::MatchPrimary)
                    + usize::from(self.local_orientation != OrientationFilter::Landscape)
                    + usize::from(self.local_folder.is_some())
                    + usize::from(self.local_sort != LocalSortMode::Newest)
            }
            NavTab::Favorites => {
                usize::from(self.fav_source != CollectionSourceFilter::All)
                    + usize::from(self.fav_resolution != ResolutionTier::Any)
                    + usize::from(self.fav_sort != CollectionSortMode::Recent)
            }
            NavTab::History => {
                usize::from(self.hist_source != CollectionSourceFilter::All)
                    + usize::from(self.hist_resolution != ResolutionTier::Any)
                    + usize::from(self.hist_sort != CollectionSortMode::Recent)
            }
            NavTab::Bing | NavTab::Settings => 0,
        }
    }

    pub fn reset_tab(&mut self, tab: NavTab) {
        let def = Self::default();
        match tab {
            NavTab::Wallhaven => {
                self.wh_resolution = def.wh_resolution;
                self.wh_aspect = def.wh_aspect;
                self.wh_categories = def.wh_categories;
                self.wh_top_range = def.wh_top_range;
                self.wh_color = None;
            }
            NavTab::Pexels => {
                self.px_resolution = def.px_resolution;
                self.px_orientation = def.px_orientation;
                self.px_color = None;
            }
            NavTab::Unsplash => {
                self.us_resolution = def.us_resolution;
                self.us_orientation = def.us_orientation;
                self.us_color = None;
                self.us_order = def.us_order;
            }
            NavTab::Konachan => {
                self.kc_resolution = def.kc_resolution;
                self.kc_orientation = def.kc_orientation;
            }
            NavTab::Local => {
                self.local_resolution = def.local_resolution;
                self.local_orientation = def.local_orientation;
                self.local_folder = None;
                self.local_sort = def.local_sort;
            }
            NavTab::Favorites => {
                self.fav_source = def.fav_source;
                self.fav_resolution = def.fav_resolution;
                self.fav_sort = def.fav_sort;
            }
            NavTab::History => {
                self.hist_source = def.hist_source;
                self.hist_resolution = def.hist_resolution;
                self.hist_sort = def.hist_sort;
            }
            NavTab::Bing | NavTab::Settings => {}
        }
    }

    pub fn remove_chip(&mut self, tab: NavTab, kind: FilterChipKind) {
        match (tab, kind) {
            (NavTab::Wallhaven, FilterChipKind::Resolution) => {
                self.wh_resolution = ResolutionTier::MatchPrimary;
            }
            (NavTab::Wallhaven, FilterChipKind::Aspect) => {
                self.wh_aspect = AspectFilter::Primary;
            }
            (NavTab::Wallhaven, FilterChipKind::Categories) => {
                self.wh_categories = "111".to_string();
            }
            (NavTab::Wallhaven, FilterChipKind::TopRange) => {
                self.wh_top_range = WallhavenTopRange::Month1;
            }
            (NavTab::Wallhaven, FilterChipKind::Color) => self.wh_color = None,

            (NavTab::Pexels, FilterChipKind::Resolution) => {
                self.px_resolution = ResolutionTier::MatchPrimary;
            }
            (NavTab::Pexels, FilterChipKind::Orientation) => {
                self.px_orientation = OrientationFilter::Landscape;
            }
            (NavTab::Pexels, FilterChipKind::Color) => self.px_color = None,

            (NavTab::Unsplash, FilterChipKind::Resolution) => {
                self.us_resolution = ResolutionTier::MatchPrimary;
            }
            (NavTab::Unsplash, FilterChipKind::Orientation) => {
                self.us_orientation = OrientationFilter::Landscape;
            }
            (NavTab::Unsplash, FilterChipKind::Color) => self.us_color = None,
            (NavTab::Unsplash, FilterChipKind::UnsplashOrder) => {
                self.us_order = UnsplashOrder::Relevant;
            }

            (NavTab::Konachan, FilterChipKind::Resolution) => {
                self.kc_resolution = ResolutionTier::MatchPrimary;
            }
            (NavTab::Konachan, FilterChipKind::Orientation) => {
                self.kc_orientation = OrientationFilter::Landscape;
            }

            (NavTab::Local, FilterChipKind::Resolution) => {
                self.local_resolution = ResolutionTier::MatchPrimary;
            }
            (NavTab::Local, FilterChipKind::Orientation) => {
                self.local_orientation = OrientationFilter::Landscape;
            }
            (NavTab::Local, FilterChipKind::LocalFolder) => self.local_folder = None,
            (NavTab::Local, FilterChipKind::LocalSort) => {
                self.local_sort = LocalSortMode::Newest;
            }

            (NavTab::Favorites, FilterChipKind::CollectionSource) => {
                self.fav_source = CollectionSourceFilter::All;
            }
            (NavTab::Favorites, FilterChipKind::Resolution) => {
                self.fav_resolution = ResolutionTier::Any;
            }
            (NavTab::Favorites, FilterChipKind::CollectionSort) => {
                self.fav_sort = CollectionSortMode::Recent;
            }

            (NavTab::History, FilterChipKind::CollectionSource) => {
                self.hist_source = CollectionSourceFilter::All;
            }
            (NavTab::History, FilterChipKind::Resolution) => {
                self.hist_resolution = ResolutionTier::Any;
            }
            (NavTab::History, FilterChipKind::CollectionSort) => {
                self.hist_sort = CollectionSortMode::Recent;
            }
            _ => {}
        }
    }

    pub fn active_color(&self, tab: NavTab) -> Option<ColorSwatch> {
        match tab {
            NavTab::Wallhaven => self.wh_color,
            NavTab::Pexels => self.px_color,
            NavTab::Unsplash => self.us_color,
            _ => None,
        }
    }

    pub fn set_color(&mut self, tab: NavTab, swatch: Option<ColorSwatch>) {
        match tab {
            NavTab::Wallhaven => self.wh_color = swatch,
            NavTab::Pexels => self.px_color = swatch,
            NavTab::Unsplash => self.us_color = swatch,
            _ => {}
        }
    }
}

fn format_categories_label(bits: &str) -> String {
    let b = bits.as_bytes();
    let mut parts = Vec::with_capacity(3);
    if b.first().copied() == Some(b'1') {
        parts.push("常规");
    }
    if b.get(1).copied() == Some(b'1') {
        parts.push("动漫");
    }
    if b.get(2).copied() == Some(b'1') {
        parts.push("人物");
    }
    parts.join("/")
}

fn section_label(text: &'static str, tokens: FluentTokens) -> AnyElement {
    div()
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tokens.muted)
        .child(text)
        .into_any_element()
}

fn filter_pill(
    id: impl Into<SharedString>,
    label: &'static str,
    active: bool,
    tokens: FluentTokens,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    div()
        .id(id.into())
        .role(Role::Button)
        .test_support()
        .aria_label(label)
        .h(px(26.0))
        .px(px(10.0))
        .rounded(px(7.0))
        .bg(if active {
            tokens.primary_bg
        } else {
            tokens.segment_track
        })
        .border_1()
        .border_color(if active {
            tokens.primary_bg
        } else {
            tokens.border
        })
        .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if active {
            tokens.primary_fg
        } else {
            tokens.text
        })
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn render_pill_group(
    title: &'static str,
    pills: Vec<AnyElement>,
    tokens: FluentTokens,
) -> AnyElement {
    let mut row = div().flex().flex_row().flex_wrap().gap(px(5.0));
    for p in pills {
        row = row.child(p);
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(section_label(title, tokens))
        .child(row)
        .into_any_element()
}

fn render_color_palette(
    tab: NavTab,
    selected: Option<ColorSwatch>,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let mut row = div().flex().flex_row().flex_wrap().gap(px(6.0));
    for (idx, swatch) in ColorSwatch::ALL.iter().enumerate() {
        let s = *swatch;
        let active = selected == Some(s);
        let fill = rgba(s.preview_rgba());
        row = row.child(
            div()
                .id(SharedString::from(format!("filter-color-{idx}")))
                .role(Role::Button)
                .test_support()
                .aria_label(s.label())
                .size(px(24.0))
                .rounded(px(999.0))
                .border_2()
                .border_color(if active {
                    tokens.primary_bg
                } else {
                    rgba(0x00000000).into()
                })
                .flex()
                .items_center()
                .justify_center()
                .tooltip(ui_tooltip(s.label()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_color_filter(tab, s, cx);
                }))
                .child(
                    div()
                        .size(px(17.0))
                        .rounded(px(999.0))
                        .bg(fill)
                        .border_1()
                        .border_color(tokens.border),
                ),
        );
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(section_label("主色调", tokens))
        .child(row)
        .into_any_element()
}

pub(crate) fn render_active_filter_chips(
    view: &MainWindow,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> Option<AnyElement> {
    let tab = view.active_tab;
    let f = &view.tab_filters;
    let mut chips: Vec<(FilterChipKind, String, Option<u32>)> = Vec::new();
    match tab {
        NavTab::Wallhaven => {
            if f.wh_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.wh_resolution.label()),
                    None,
                ));
            }
            if f.wh_aspect != AspectFilter::Primary {
                chips.push((
                    FilterChipKind::Aspect,
                    format!("比例 {}", f.wh_aspect.label()),
                    None,
                ));
            }
            if f.wh_categories != "111" {
                chips.push((
                    FilterChipKind::Categories,
                    format!("分类 {}", format_categories_label(&f.wh_categories)),
                    None,
                ));
            }
            if view.wallhaven_sorting == app_domain::WallhavenSorting::Toplist
                && f.wh_top_range != WallhavenTopRange::Month1
            {
                chips.push((
                    FilterChipKind::TopRange,
                    format!("榜单 {}", f.wh_top_range.label()),
                    None,
                ));
            }
            if let Some(c) = f.wh_color {
                chips.push((
                    FilterChipKind::Color,
                    c.label().to_string(),
                    Some(c.preview_rgba()),
                ));
            }
        }
        NavTab::Pexels => {
            if f.px_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.px_resolution.label()),
                    None,
                ));
            }
            if f.px_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    f.px_orientation.label().to_string(),
                    None,
                ));
            }
            if let Some(c) = f.px_color {
                chips.push((
                    FilterChipKind::Color,
                    c.label().to_string(),
                    Some(c.preview_rgba()),
                ));
            }
        }
        NavTab::Unsplash => {
            if f.us_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.us_resolution.label()),
                    None,
                ));
            }
            if f.us_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    f.us_orientation.label().to_string(),
                    None,
                ));
            }
            if f.us_order != UnsplashOrder::Relevant {
                chips.push((
                    FilterChipKind::UnsplashOrder,
                    format!("排序 {}", f.us_order.label()),
                    None,
                ));
            }
            if let Some(c) = f.us_color {
                chips.push((
                    FilterChipKind::Color,
                    c.label().to_string(),
                    Some(c.preview_rgba()),
                ));
            }
        }
        NavTab::Konachan => {
            if f.kc_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.kc_resolution.label()),
                    None,
                ));
            }
            if f.kc_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    f.kc_orientation.label().to_string(),
                    None,
                ));
            }
        }
        NavTab::Local => {
            if f.local_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.local_resolution.label()),
                    None,
                ));
            }
            if f.local_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    f.local_orientation.label().to_string(),
                    None,
                ));
            }
            if let Some(folder) = &f.local_folder {
                let name = folder
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("指定目录");
                chips.push((FilterChipKind::LocalFolder, format!("目录 {name}"), None));
            }
            if f.local_sort != LocalSortMode::Newest {
                chips.push((
                    FilterChipKind::LocalSort,
                    format!("排序 {}", f.local_sort.label()),
                    None,
                ));
            }
        }
        NavTab::Favorites => {
            if f.fav_source != CollectionSourceFilter::All {
                chips.push((
                    FilterChipKind::CollectionSource,
                    f.fav_source.label().to_string(),
                    None,
                ));
            }
            if f.fav_resolution != ResolutionTier::Any {
                chips.push((
                    FilterChipKind::Resolution,
                    f.fav_resolution.label().to_string(),
                    None,
                ));
            }
            if f.fav_sort != CollectionSortMode::Recent {
                chips.push((
                    FilterChipKind::CollectionSort,
                    format!("排序 {}", f.fav_sort.label()),
                    None,
                ));
            }
        }
        NavTab::History => {
            if f.hist_source != CollectionSourceFilter::All {
                chips.push((
                    FilterChipKind::CollectionSource,
                    f.hist_source.label().to_string(),
                    None,
                ));
            }
            if f.hist_resolution != ResolutionTier::Any {
                chips.push((
                    FilterChipKind::Resolution,
                    f.hist_resolution.label().to_string(),
                    None,
                ));
            }
            if f.hist_sort != CollectionSortMode::Recent {
                chips.push((
                    FilterChipKind::CollectionSort,
                    format!("排序 {}", f.hist_sort.label()),
                    None,
                ));
            }
        }
        NavTab::Bing | NavTab::Settings => return None,
    }

    if chips.is_empty() {
        return None;
    }

    let mut strip = div()
        .id("active-filter-chips")
        .test_support()
        .w_full()
        .px_4()
        .pt_1()
        .pb(px(2.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0));

    for (kind, label, dot_rgba) in chips {
        let mut chip = div()
            .id(SharedString::from(format!("active-chip-{kind:?}")))
            .role(Role::Button)
            .test_support()
            .aria_label(format!("移除筛选 {label}"))
            .h(px(24.0))
            .px(px(9.0))
            .rounded(px(999.0))
            .bg(tokens.segment_track)
            .border_1()
            .border_color(tokens.border)
            .hover(|style| style.bg(tokens.hover))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .text_size(px(11.0))
            .text_color(tokens.text)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.remove_filter_chip(tab, kind, cx);
            }));
        if let Some(hex) = dot_rgba {
            chip = chip.child(
                div()
                    .size(px(10.0))
                    .rounded(px(999.0))
                    .bg(rgba(hex))
                    .border_1()
                    .border_color(tokens.border),
            );
        }
        chip = chip
            .child(label)
            .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted));
        strip = strip.child(chip);
    }

    strip = strip.child(
        div()
            .id("active-chips-reset-btn")
            .role(Role::Button)
            .test_support()
            .aria_label("重置筛选")
            .h(px(24.0))
            .px(px(8.0))
            .rounded(px(999.0))
            .hover(|style| style.bg(tokens.hover))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(tokens.muted)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.reset_tab_filters(tab, cx);
            }))
            .child("重置"),
    );

    Some(strip.into_any_element())
}

pub(crate) fn render_filter_popover(
    view: &MainWindow,
    window: &gpui_kit::Window,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let tab = view.active_tab;
    let f = &view.tab_filters;
    let wh_is_toplist = view.wallhaven_sorting == app_domain::WallhavenSorting::Toplist;
    let active_count = f.active_count(tab, wh_is_toplist);
    let max_body_h = (f32::from(window.viewport_size().height) - 128.0).max(160.0);

    let mut body = div().w_full().flex().flex_col().gap(px(12.0));
    match tab {
        NavTab::Bing => {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(tokens.muted)
                    .child("Bing 搜索仅匹配当前所选年月（支持空格多词组合）。如需浏览更多壁纸，请点击左上角年份/月份切换。"),
            );
        }
        NavTab::Wallhaven => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.wh_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let aspect_pills = AspectFilter::ALL
                .iter()
                .map(|aspect| {
                    let a = *aspect;
                    filter_pill(
                        format!("filter-aspect-{a:?}"),
                        a.label(),
                        f.wh_aspect == a,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_wh_aspect_filter(a, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("屏幕比例", aspect_pills, tokens));

            let cat_bytes = f.wh_categories.as_bytes();
            let cat_pills = [(0usize, "常规"), (1usize, "动漫"), (2usize, "人物")]
                .into_iter()
                .map(|(bit, label)| {
                    let active = cat_bytes.get(bit).copied() == Some(b'1');
                    filter_pill(
                        format!("filter-cat-{bit}"),
                        label,
                        active,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.toggle_wh_category_bit(bit, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分类", cat_pills, tokens));

            if wh_is_toplist {
                let tr_pills = WallhavenTopRange::ALL
                    .iter()
                    .map(|tr| {
                        let range = *tr;
                        filter_pill(
                            format!("filter-toprange-{range:?}"),
                            range.label(),
                            f.wh_top_range == range,
                            tokens,
                            cx.listener(move |this, _, _, cx| this.set_wh_top_range(range, cx)),
                        )
                    })
                    .collect();
                body = body.child(render_pill_group("榜单时间", tr_pills, tokens));
            }

            body = body.child(render_color_palette(tab, f.wh_color, tokens, cx));
        }
        NavTab::Pexels => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.px_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.px_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));
            body = body.child(render_color_palette(tab, f.px_color, tokens, cx));
        }
        NavTab::Unsplash => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.us_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.us_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));

            let order_pills = UnsplashOrder::ALL
                .iter()
                .map(|order| {
                    let o = *order;
                    filter_pill(
                        format!("filter-us-order-{o:?}"),
                        o.label(),
                        f.us_order == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_unsplash_order(o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("排序", order_pills, tokens));
            body = body.child(render_color_palette(tab, f.us_color, tokens, cx));
        }
        NavTab::Konachan => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.kc_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.kc_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));
            body = body.child(div().text_size(px(11.0)).text_color(tokens.muted).child(
                "来源：konachan.net（已严格锁定全年龄 rating:safe，搜索支持最多 2 个英文标签）",
            ));
        }
        NavTab::Local => {
            let res_pills = ResolutionTier::ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        f.local_resolution == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let ori_pills = OrientationFilter::ALL
                .iter()
                .map(|ori| {
                    let o = *ori;
                    filter_pill(
                        format!("filter-ori-{o:?}"),
                        o.label(),
                        f.local_orientation == o,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_orientation_filter(tab, o, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("方向", ori_pills, tokens));

            let folders = view.config_snapshot().local_folder_paths;
            if folders.len() > 1 {
                let mut folder_pills = vec![filter_pill(
                    "filter-local-dir-all",
                    "全部",
                    f.local_folder.is_none(),
                    tokens,
                    cx.listener(|this, _, _, cx| this.set_local_folder_filter(None, cx)),
                )];
                for (idx, folder) in folders.into_iter().enumerate() {
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("目录")
                        .to_string();
                    let tip = folder.display().to_string();
                    let active = f.local_folder.as_ref() == Some(&folder);
                    folder_pills.push(
                        div()
                            .id(SharedString::from(format!("filter-local-dir-{idx}")))
                            .role(Role::Button)
                            .test_support()
                            .aria_label(name.clone())
                            .h(px(26.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .bg(if active {
                                tokens.primary_bg
                            } else {
                                tokens.segment_track
                            })
                            .border_1()
                            .border_color(if active {
                                tokens.primary_bg
                            } else {
                                tokens.border
                            })
                            .when(!active, |d| d.hover(|style| style.bg(tokens.hover)))
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .text_color(if active {
                                tokens.primary_fg
                            } else {
                                tokens.text
                            })
                            .tooltip(ui_tooltip_text(tip))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_local_folder_filter(Some(folder.clone()), cx);
                            }))
                            .child(name)
                            .into_any_element(),
                    );
                }
                body = body.child(render_pill_group("目录", folder_pills, tokens));
            }

            let sort_pills = LocalSortMode::ALL
                .iter()
                .map(|mode| {
                    let m = *mode;
                    filter_pill(
                        format!("filter-local-sort-{m:?}"),
                        m.label(),
                        f.local_sort == m,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_local_sort_mode(m, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("排序", sort_pills, tokens));
        }
        NavTab::Favorites | NavTab::History => {
            let (cur_source, cur_res, cur_sort) = if tab == NavTab::Favorites {
                (f.fav_source, f.fav_resolution, f.fav_sort)
            } else {
                (f.hist_source, f.hist_resolution, f.hist_sort)
            };

            let src_pills = CollectionSourceFilter::ALL
                .iter()
                .map(|src| {
                    let s = *src;
                    filter_pill(
                        format!("filter-col-src-{s:?}"),
                        s.label(),
                        cur_source == s,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.set_collection_source_filter(tab, s, cx)
                        }),
                    )
                })
                .collect();
            body = body.child(render_pill_group("图源", src_pills, tokens));

            let res_pills = ResolutionTier::COLLECTION_ALL
                .iter()
                .map(|tier| {
                    let t = *tier;
                    filter_pill(
                        format!("filter-res-{t:?}"),
                        t.label(),
                        cur_res == t,
                        tokens,
                        cx.listener(move |this, _, _, cx| this.set_resolution_filter(tab, t, cx)),
                    )
                })
                .collect();
            body = body.child(render_pill_group("分辨率", res_pills, tokens));

            let sort_pills = CollectionSortMode::ALL
                .iter()
                .map(|mode| {
                    let m = *mode;
                    filter_pill(
                        format!("filter-col-sort-{m:?}"),
                        m.label(),
                        cur_sort == m,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.set_collection_sort_mode(tab, m, cx)
                        }),
                    )
                })
                .collect();
            body = body.child(render_pill_group("排序", sort_pills, tokens));
        }
        NavTab::Settings => {}
    }

    let mut header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.text)
                .child("筛选"),
        );
    if active_count > 0 {
        header = header.child(
            div()
                .id("filter-popover-reset-btn")
                .role(Role::Button)
                .test_support()
                .aria_label("重置筛选")
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .hover(|style| style.bg(tokens.hover))
                .text_size(px(11.5))
                .text_color(tokens.muted)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.reset_tab_filters(tab, cx);
                }))
                .child("重置"),
        );
    }

    div()
        .id("filter-popover-layer")
        .absolute()
        .top(px(46.0))
        .left_0()
        .right_0()
        .bottom_0()
        .on_click(cx.listener(|this, _, _, cx| {
            this.filter_popover_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("filter-popover-panel")
                .role(Role::Dialog)
                .test_support()
                .aria_label("筛选条件")
                .track_focus(&view.filter_focus)
                .absolute()
                .top(px(0.0))
                .right(px(14.0))
                .w(px(320.0))
                .p(px(14.0))
                .rounded(px(12.0))
                .bg(tokens.surface)
                .border_1()
                .border_color(tokens.border)
                .shadow_md()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }))
                .child(header)
                .child(
                    div()
                        .id("filter-popover-body")
                        .w_full()
                        .max_h(px(max_body_h))
                        .overflow_y_scroll()
                        .pr(px(2.0))
                        .child(body),
                ),
        )
        .into_any_element()
}

pub(crate) fn render_search_suggestions(
    view: &MainWindow,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> Option<AnyElement> {
    let tab = view.active_tab;
    let is_online = tab.is_online_tag_feed();
    let recent = view.service.snapshot().state.recent_searches;
    if recent.is_empty() && !is_online {
        return None;
    }

    let mut content = div().w_full().flex().flex_col().gap(px(10.0));

    if !recent.is_empty() {
        let head = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(section_label("最近搜索", tokens))
            .child(
                div()
                    .id("recent-searches-clear")
                    .role(Role::Button)
                    .test_support()
                    .aria_label("清空最近搜索")
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .hover(|style| style.bg(tokens.hover))
                    .text_size(px(11.0))
                    .text_color(tokens.muted)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clear_recent_searches(cx);
                    }))
                    .child("清空"),
            );
        let mut row = div().flex().flex_row().flex_wrap().gap(px(5.0));
        for (idx, term) in recent.into_iter().enumerate() {
            let term_apply = term.clone();
            let term_remove = term.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("recent-search-{idx}")))
                    .role(Role::Button)
                    .test_support()
                    .aria_label(term.clone())
                    .h(px(24.0))
                    .pl(px(9.0))
                    .pr(px(4.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.border)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .text_size(px(11.5))
                    .text_color(tokens.text)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_search_suggestion(&term_apply, window, cx);
                    }))
                    .child(term)
                    .child(
                        div()
                            .id(SharedString::from(format!("recent-search-del-{idx}")))
                            .role(Role::Button)
                            .test_support()
                            .aria_label("删除搜索记录")
                            .size(px(16.0))
                            .rounded(px(999.0))
                            .hover(|style| style.bg(tokens.border))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_recent_search(&term_remove, cx);
                            }))
                            .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
                    ),
            );
        }
        content = content.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(head)
                .child(row),
        );
    }

    if is_online {
        let tags = if tab == NavTab::Konachan {
            ANIME_INSPIRATION_TAGS
        } else {
            ONLINE_INSPIRATION_TAGS
        };
        let mut row = div().flex().flex_row().flex_wrap().gap(px(5.0));
        for tag in tags {
            let tag_str = (*tag).to_string();
            row = row.child(
                div()
                    .id(SharedString::from(format!("suggest-tag-{tag}")))
                    .role(Role::Button)
                    .test_support()
                    .aria_label(*tag)
                    .h(px(24.0))
                    .px(px(9.0))
                    .rounded(px(999.0))
                    .bg(tokens.segment_track)
                    .border_1()
                    .border_color(tokens.border)
                    .hover(|style| style.bg(tokens.hover))
                    .flex()
                    .items_center()
                    .text_size(px(11.5))
                    .text_color(tokens.text)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_search_suggestion(&tag_str, window, cx);
                    }))
                    .child(*tag),
            );
        }
        content = content.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_label("灵感标签", tokens))
                .child(row),
        );
    }

    Some(
        div()
            .id("search-suggest-layer")
            .absolute()
            .top(px(46.0))
            .left_0()
            .right_0()
            .bottom_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.search_suggest_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("search-suggest-panel")
                    .role(Role::Dialog)
                    .test_support()
                    .aria_label("搜索建议")
                    .absolute()
                    .top(px(0.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("search-suggest-card")
                            .w(px(360.0))
                            .p(px(12.0))
                            .rounded(px(12.0))
                            .bg(tokens.surface)
                            .border_1()
                            .border_color(tokens.border)
                            .shadow_md()
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.stop_propagation();
                            }))
                            .child(content),
                    ),
            )
            .into_any_element(),
    )
}

trait FilterWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}

impl<T> FilterWhenExt for T {}
