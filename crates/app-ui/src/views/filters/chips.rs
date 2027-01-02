use app_domain::{
    AspectFilter, CollectionSortMode, LocalSortMode, OrientationFilter, ResolutionTier,
    UnsplashOrder, WallhavenTopRange,
};
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _, div, px, rgba,
};

use crate::theme::FluentTokens;
use crate::views::main_window::{MainWindow, NavTab};
use crate::views::primitives::{FONT_CAPTION_PX, RADIUS_FULL_PX, focus_ring_visible, rem_px};

use super::ghost_caption_button;
use super::state::{CollectionSourceFilter, FilterChipKind, WH_CAT_ALL};

const WH_CAT_LABELS: [&str; 8] = [
    "",
    "常规",
    "动漫",
    "常规/动漫",
    "人物",
    "常规/人物",
    "动漫/人物",
    "常规/动漫/人物",
];

fn chip_id(kind: FilterChipKind) -> &'static str {
    match kind {
        FilterChipKind::Resolution => "active-chip-Resolution",
        FilterChipKind::Aspect => "active-chip-Aspect",
        FilterChipKind::Categories => "active-chip-Categories",
        FilterChipKind::TopRange => "active-chip-TopRange",
        FilterChipKind::Color => "active-chip-Color",
        FilterChipKind::Orientation => "active-chip-Orientation",
        FilterChipKind::UnsplashOrder => "active-chip-UnsplashOrder",
        FilterChipKind::LocalFolder => "active-chip-LocalFolder",
        FilterChipKind::LocalSort => "active-chip-LocalSort",
        FilterChipKind::CollectionSource => "active-chip-CollectionSource",
        FilterChipKind::CollectionSort => "active-chip-CollectionSort",
    }
}

pub(crate) fn render_active_filter_chips(
    view: &MainWindow,
    tokens: FluentTokens,
    cx: &mut Context<MainWindow>,
) -> Option<AnyElement> {
    let tab = view.active_tab;
    let f = &view.tab_filters;
    let mut chips: Vec<(FilterChipKind, SharedString, Option<u32>)> = Vec::new();
    match tab {
        NavTab::Wallhaven => {
            if f.wh_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.wh_resolution.label()).into(),
                    None,
                ));
            }
            if f.wh_aspect != AspectFilter::Primary {
                chips.push((
                    FilterChipKind::Aspect,
                    format!("比例 {}", f.wh_aspect.label()).into(),
                    None,
                ));
            }
            if f.wh_categories != WH_CAT_ALL {
                let label = WH_CAT_LABELS[(f.wh_categories & WH_CAT_ALL) as usize];
                chips.push((
                    FilterChipKind::Categories,
                    format!("分类 {label}").into(),
                    None,
                ));
            }
            if view.cached_config.wallhaven_sorting == app_domain::WallhavenSorting::Toplist
                && f.wh_top_range != WallhavenTopRange::Month1
            {
                chips.push((
                    FilterChipKind::TopRange,
                    format!("榜单 {}", f.wh_top_range.label()).into(),
                    None,
                ));
            }
            if let Some(c) = f.wh_color {
                chips.push((
                    FilterChipKind::Color,
                    SharedString::from(c.label()),
                    Some(c.preview_rgba()),
                ));
            }
        }
        NavTab::Pexels => {
            if f.px_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.px_resolution.label()).into(),
                    None,
                ));
            }
            if f.px_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    SharedString::from(f.px_orientation.label()),
                    None,
                ));
            }
            if let Some(c) = f.px_color {
                chips.push((
                    FilterChipKind::Color,
                    SharedString::from(c.label()),
                    Some(c.preview_rgba()),
                ));
            }
        }
        NavTab::Unsplash => {
            if f.us_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.us_resolution.label()).into(),
                    None,
                ));
            }
            if f.us_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    SharedString::from(f.us_orientation.label()),
                    None,
                ));
            }
            if f.us_order != UnsplashOrder::Relevant {
                chips.push((
                    FilterChipKind::UnsplashOrder,
                    format!("排序 {}", f.us_order.label()).into(),
                    None,
                ));
            }
            if let Some(c) = f.us_color {
                chips.push((
                    FilterChipKind::Color,
                    SharedString::from(c.label()),
                    Some(c.preview_rgba()),
                ));
            }
        }
        NavTab::Konachan => {
            if f.kc_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.kc_resolution.label()).into(),
                    None,
                ));
            }
            if f.kc_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    SharedString::from(f.kc_orientation.label()),
                    None,
                ));
            }
        }
        NavTab::Local => {
            if f.local_resolution != ResolutionTier::MatchPrimary {
                chips.push((
                    FilterChipKind::Resolution,
                    format!("分辨率 {}", f.local_resolution.label()).into(),
                    None,
                ));
            }
            if f.local_orientation != OrientationFilter::Landscape {
                chips.push((
                    FilterChipKind::Orientation,
                    SharedString::from(f.local_orientation.label()),
                    None,
                ));
            }
            if let Some(folder) = &f.local_folder {
                let name = folder
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("指定目录");
                chips.push((
                    FilterChipKind::LocalFolder,
                    format!("目录 {name}").into(),
                    None,
                ));
            }
            if f.local_sort != LocalSortMode::Newest {
                chips.push((
                    FilterChipKind::LocalSort,
                    format!("排序 {}", f.local_sort.label()).into(),
                    None,
                ));
            }
        }
        NavTab::Favorites | NavTab::History => {
            if let Some(col) = f.collection(tab) {
                if col.source != CollectionSourceFilter::All {
                    chips.push((
                        FilterChipKind::CollectionSource,
                        SharedString::from(col.source.label()),
                        None,
                    ));
                }
                if col.resolution != ResolutionTier::Any {
                    chips.push((
                        FilterChipKind::Resolution,
                        SharedString::from(col.resolution.label()),
                        None,
                    ));
                }
                if col.sort != CollectionSortMode::Recent {
                    chips.push((
                        FilterChipKind::CollectionSort,
                        format!("排序 {}", col.sort.label()).into(),
                        None,
                    ));
                }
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
        .pb(rem_px(2.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(rem_px(6.0));

    for (kind, label, dot_rgba) in chips {
        let mut chip = focus_ring_visible(
            BaseButton::new(chip_id(kind))
                .accessibility_label(format!("移除筛选 {label}"))
                .h(rem_px(24.0))
                .px(rem_px(9.0))
                .rounded(px(RADIUS_FULL_PX))
                .bg(tokens.segment_track)
                .border_1()
                .border_color(tokens.control_border)
                .hover(|style| style.bg(tokens.hover))
                .flex()
                .flex_row()
                .items_center()
                .gap(rem_px(5.0))
                .text_size(rem_px(FONT_CAPTION_PX))
                .text_color(tokens.text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_filter_chip(tab, kind, cx);
                })),
            tokens.ring,
        );
        if let Some(hex) = dot_rgba {
            chip = chip.child(
                div()
                    .size(rem_px(10.0))
                    .rounded(px(RADIUS_FULL_PX))
                    .bg(rgba(hex))
                    .border_1()
                    .border_color(tokens.control_border),
            );
        }
        chip = chip
            .child(label)
            .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted));
        strip = strip.child(chip);
    }

    strip = strip.child(
        ghost_caption_button(
            "active-chips-reset-btn",
            "重置",
            "重置筛选",
            RADIUS_FULL_PX,
            tokens,
            cx.listener(move |this, _, _, cx| {
                this.reset_tab_filters(tab, cx);
            }),
        )
        .h(rem_px(24.0))
        .px(rem_px(8.0)),
    );

    Some(strip.into_any_element())
}
