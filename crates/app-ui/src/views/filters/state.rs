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

pub(crate) const WH_CAT_ALL: u8 = 0b111;
const WH_CAT_STRINGS: [&str; 8] = ["000", "100", "010", "110", "001", "101", "011", "111"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CollectionFilters {
    pub source: CollectionSourceFilter,
    pub resolution: ResolutionTier,
    pub sort: CollectionSortMode,
}

impl Default for CollectionFilters {
    fn default() -> Self {
        Self {
            source: CollectionSourceFilter::All,
            resolution: ResolutionTier::Any,
            sort: CollectionSortMode::Recent,
        }
    }
}

impl CollectionFilters {
    fn active_count(self) -> usize {
        usize::from(self.source != CollectionSourceFilter::All)
            + usize::from(self.resolution != ResolutionTier::Any)
            + usize::from(self.sort != CollectionSortMode::Recent)
    }

    fn remove_chip(&mut self, kind: FilterChipKind) {
        match kind {
            FilterChipKind::CollectionSource => self.source = CollectionSourceFilter::All,
            FilterChipKind::Resolution => self.resolution = ResolutionTier::Any,
            FilterChipKind::CollectionSort => self.sort = CollectionSortMode::Recent,
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TabFilterState {
    pub wh_resolution: ResolutionTier,
    pub wh_aspect: AspectFilter,
    /// Bit 0 = General, bit 1 = Anime, bit 2 = People.
    pub wh_categories: u8,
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

    pub fav: CollectionFilters,
    pub hist: CollectionFilters,
}

impl Default for TabFilterState {
    fn default() -> Self {
        Self {
            wh_resolution: ResolutionTier::MatchPrimary,
            wh_aspect: AspectFilter::Primary,
            wh_categories: WH_CAT_ALL,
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
            fav: CollectionFilters::default(),
            hist: CollectionFilters::default(),
        }
    }
}

impl TabFilterState {
    pub(crate) fn wh_categories_str(&self) -> &'static str {
        WH_CAT_STRINGS[(self.wh_categories & WH_CAT_ALL) as usize]
    }

    pub(crate) fn collection(&self, tab: NavTab) -> Option<CollectionFilters> {
        match tab {
            NavTab::Favorites => Some(self.fav),
            NavTab::History => Some(self.hist),
            _ => None,
        }
    }

    pub(crate) fn collection_mut(&mut self, tab: NavTab) -> Option<&mut CollectionFilters> {
        match tab {
            NavTab::Favorites => Some(&mut self.fav),
            NavTab::History => Some(&mut self.hist),
            _ => None,
        }
    }

    pub fn active_count(&self, tab: NavTab, wh_is_toplist: bool) -> usize {
        match tab {
            NavTab::Wallhaven => {
                usize::from(self.wh_resolution != ResolutionTier::MatchPrimary)
                    + usize::from(self.wh_aspect != AspectFilter::Primary)
                    + usize::from(self.wh_categories != WH_CAT_ALL)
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
            NavTab::Favorites => self.fav.active_count(),
            NavTab::History => self.hist.active_count(),
            NavTab::Bing | NavTab::Settings => 0,
        }
    }

    pub fn reset_tab(&mut self, tab: NavTab) {
        match tab {
            NavTab::Wallhaven => {
                self.wh_resolution = ResolutionTier::MatchPrimary;
                self.wh_aspect = AspectFilter::Primary;
                self.wh_categories = WH_CAT_ALL;
                self.wh_top_range = WallhavenTopRange::Month1;
                self.wh_color = None;
            }
            NavTab::Pexels => {
                self.px_resolution = ResolutionTier::MatchPrimary;
                self.px_orientation = OrientationFilter::Landscape;
                self.px_color = None;
            }
            NavTab::Unsplash => {
                self.us_resolution = ResolutionTier::MatchPrimary;
                self.us_orientation = OrientationFilter::Landscape;
                self.us_color = None;
                self.us_order = UnsplashOrder::Relevant;
            }
            NavTab::Konachan => {
                self.kc_resolution = ResolutionTier::MatchPrimary;
                self.kc_orientation = OrientationFilter::Landscape;
            }
            NavTab::Local => {
                self.local_resolution = ResolutionTier::MatchPrimary;
                self.local_orientation = OrientationFilter::Landscape;
                self.local_folder = None;
                self.local_sort = LocalSortMode::Newest;
            }
            NavTab::Favorites => self.fav = CollectionFilters::default(),
            NavTab::History => self.hist = CollectionFilters::default(),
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
            (NavTab::Wallhaven, FilterChipKind::Categories) => self.wh_categories = WH_CAT_ALL,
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

            (NavTab::Favorites | NavTab::History, _) => {
                if let Some(col) = self.collection_mut(tab) {
                    col.remove_chip(kind);
                }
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
