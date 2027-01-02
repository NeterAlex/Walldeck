use std::collections::VecDeque;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Entity, ImageCache, ImageCacheError, ImageCacheItem, RenderImage,
    Resource, Window,
};

/// Hard cap for L1 decoded thumbnail textures in RAM/VRAM (100 MiB).
pub const DEFAULT_L1_LIMIT_BYTES: usize = 100 * 1024 * 1024;
/// Fallback cap on simultaneous thumbnail entries before pixel dimensions finish decoding.
const DEFAULT_MAX_ENTRIES: usize = 256;

struct CacheEntry {
    resource: Resource,
    item: ImageCacheItem,
    bytes: usize,
    measured: bool,
    is_error: bool,
}

/// Byte-bounded LRU `ImageCache` that explicitly calls `cx.drop_image(...)` on
/// eviction and supports deterministic full release when the main window closes.
pub struct L1ImageCache {
    max_bytes: usize,
    max_entries: usize,
    total_bytes: usize,
    error_count: usize,
    items: VecDeque<CacheEntry>,
}

impl L1ImageCache {
    pub fn new(max_bytes: usize, cx: &mut App) -> Entity<Self> {
        Self::with_limits(max_bytes, DEFAULT_MAX_ENTRIES, cx)
    }

    pub fn with_limits(max_bytes: usize, max_entries: usize, cx: &mut App) -> Entity<Self> {
        let cache = cx.new(|_| Self {
            max_bytes: max_bytes.max(1024 * 1024),
            max_entries: max_entries.max(1),
            total_bytes: 0,
            error_count: 0,
            items: VecDeque::new(),
        });
        cx.observe_release(&cache, |cache, cx| {
            let (dropped, freed) = cache.drain_and_drop(None, cx);
            if dropped > 0 {
                tracing::info!(
                    dropped_entries = dropped,
                    freed_mb = format!("{:.2}", freed as f64 / (1024.0 * 1024.0)),
                    "L1 image cache released on drop"
                );
            }
        })
        .detach();
        cache
    }

    pub fn entry_count(&self) -> usize {
        self.items.len()
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Drops all cached and in-flight image entries and frees GPU textures.
    pub fn clear_all(&mut self, window: Option<&mut Window>, cx: &mut App) -> (usize, usize) {
        self.drain_and_drop(window, cx)
    }

    /// Removes and drops a single cached entry if present.
    pub fn invalidate(
        &mut self,
        resource: &Resource,
        window: Option<&mut Window>,
        cx: &mut App,
    ) -> bool {
        let Some(idx) = self.items.iter().position(|e| &e.resource == resource) else {
            return false;
        };
        if let Some(entry) = self.items.remove(idx) {
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
            if entry.is_error {
                self.error_count = self.error_count.saturating_sub(1);
            }
            if let Some(Ok(image)) = entry.item.get() {
                cx.drop_image(image, window);
            }
            return true;
        }
        false
    }

    fn drain_and_drop(&mut self, mut window: Option<&mut Window>, cx: &mut App) -> (usize, usize) {
        let dropped = self.items.len();
        let freed = self.total_bytes;
        self.total_bytes = 0;
        self.error_count = 0;
        for entry in self.items.drain(..) {
            if let Some(Ok(image)) = entry.item.get() {
                cx.drop_image(image, window.as_deref_mut());
            }
        }
        (dropped, freed)
    }

    fn evict_over_budget(&mut self, window: &mut Window, cx: &mut App) {
        // Keep index 0 (the entry currently being rendered) so visible images never thrash.
        while self.items.len() > 1
            && (self.total_bytes > self.max_bytes || self.items.len() > self.max_entries)
        {
            // Drop oldest negative-cached errors first so transient failures never crowd out valid images.
            let err_idx = if self.error_count > 0 {
                self.items
                    .iter()
                    .enumerate()
                    .skip(1)
                    .rev()
                    .find_map(|(idx, entry)| entry.is_error.then_some(idx))
            } else {
                None
            };
            let evicted = match err_idx {
                Some(idx) => self.items.remove(idx),
                None => self.items.pop_back(),
            };
            let Some(evicted) = evicted else {
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(evicted.bytes);
            if evicted.is_error {
                self.error_count = self.error_count.saturating_sub(1);
            }
            if let Some(Ok(image)) = evicted.item.get() {
                cx.drop_image(image, Some(window));
            }
        }
    }
}

fn render_image_bytes(image: &RenderImage) -> usize {
    let mut total = 0usize;
    for frame in 0..image.frame_count() {
        let sz = image.size(frame);
        let w = usize::try_from(sz.width.0.max(0)).unwrap_or(0);
        let h = usize::try_from(sz.height.0.max(0)).unwrap_or(0);
        total = total.saturating_add(w.saturating_mul(h).saturating_mul(4));
    }
    total
}

impl ImageCache for L1ImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let entry = match self
            .items
            .iter()
            .position(|e| &e.resource == resource)
            .and_then(|idx| self.items.remove(idx))
        {
            Some(existing) => existing,
            None => CacheEntry {
                resource: resource.clone(),
                item: ImageCacheItem::new(resource, cx),
                bytes: 0,
                measured: false,
                is_error: false,
            },
        };
        self.items.push_front(entry);

        let result = self.items[0].item.use_image(window);
        if !self.items[0].measured
            && let Some(Ok(ref img)) = result
        {
            let bytes = render_image_bytes(img);
            self.items[0].bytes = bytes;
            self.items[0].measured = true;
            self.total_bytes = self.total_bytes.saturating_add(bytes);
        } else if !self.items[0].is_error && matches!(result, Some(Err(_))) {
            self.items[0].is_error = true;
            self.error_count += 1;
        }
        self.evict_over_budget(window, cx);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn l1_cache_enforces_floor_and_handles_empty_invalidation(cx: &mut TestAppContext) {
        let cache = cx.update(|cx| L1ImageCache::with_limits(128, 0, cx));
        cx.update(|cx| {
            let state = cache.read(cx);
            assert_eq!(state.max_bytes(), 1024 * 1024);
            assert_eq!(state.entry_count(), 0);
            assert_eq!(state.total_bytes(), 0);
            assert_eq!(state.max_entries, 1);
        });

        let missing = Resource::from(std::path::PathBuf::from("nonexistent.png"));
        let removed =
            cx.update(|cx| cache.update(cx, |state, cx| state.invalidate(&missing, None, cx)));
        assert!(!removed);

        let (dropped, freed) =
            cx.update(|cx| cache.update(cx, |state, cx| state.clear_all(None, cx)));
        assert_eq!((dropped, freed), (0, 0));
    }
}
