use std::path::PathBuf;

use app_domain::{
    AspectFilter, CollectionSortMode, ColorSwatch, LocalSortMode, OrientationFilter,
    ResolutionTier, UnsplashOrder, WallhavenTopRange,
};

use crate::views::main_window::NavTab;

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
