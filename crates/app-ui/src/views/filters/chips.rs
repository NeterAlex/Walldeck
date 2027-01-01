use app_domain::{
    AspectFilter, CollectionSortMode, LocalSortMode, OrientationFilter, ResolutionTier,
    UnsplashOrder, WallhavenTopRange,
};
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px, rgba,
    transparent_black,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab};
use crate::views::primitives::focus_ring_visible;

use super::state::{CollectionSourceFilter, FilterChipKind};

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
        .pb(crate::views::primitives::rem_px(2.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(crate::views::primitives::rem_px(6.0));

    for (kind, label, dot_rgba) in chips {
        let mut chip = focus_ring_visible(
            BaseButton::new(SharedString::from(format!("active-chip-{kind:?}")))
                .accessibility_label(format!("移除筛选 {label}"))
                .h(crate::views::primitives::rem_px(24.0))
                .px(crate::views::primitives::rem_px(9.0))
                .rounded(px(999.0))
                .bg(tokens.segment_track)
                .border_1()
                .border_color(tokens.border)
                .hover(|style| style.bg(tokens.hover))
                .flex()
                .flex_row()
                .items_center()
                .gap(crate::views::primitives::rem_px(5.0))
                .text_size(crate::views::primitives::rem_px(11.0))
                .text_color(tokens.text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_filter_chip(tab, kind, cx);
                })),
            tokens.ring,
        );
        if let Some(hex) = dot_rgba {
            chip = chip.child(
                div()
                    .size(crate::views::primitives::rem_px(10.0))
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

    strip = strip.child(focus_ring_visible(
        BaseButton::new("active-chips-reset-btn")
            .accessibility_label("重置筛选")
            .h(crate::views::primitives::rem_px(24.0))
            .px(crate::views::primitives::rem_px(8.0))
            .rounded(px(999.0))
            .border_1()
            .border_color(transparent_black())
            .hover(|style| style.bg(tokens.hover))
            .text_size(crate::views::primitives::rem_px(11.0))
            .text_color(tokens.muted)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.reset_tab_filters(tab, cx);
            }))
            .child("重置"),
        tokens.ring,
    ));

    Some(strip.into_any_element())
}
