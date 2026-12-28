use lru::LruCache;
use serde::{Deserialize, Serialize};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    pub doc_path: String,
    pub page_index: u32,
    pub target_width: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheStats {
    pub entries: usize,
    pub used_bytes: usize,
    pub max_bytes: usize,
}

struct CacheInner {
    lru: LruCache<CacheKey, Arc<Vec<u8>>>,
    used_bytes: usize,
    max_bytes: usize,
}

/// Ограниченный по объёму памяти LRU-кэш отрендеренных страниц PDF.
#[derive(Clone)]
pub struct PageRenderCache {
    inner: Arc<Mutex<CacheInner>>,
}

impl PageRenderCache {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        let cap = NonZeroUsize::new(max_entries.max(1)).expect("non-zero capacity");
        Self {
            inner: Arc::new(Mutex::new(CacheInner {
                lru: LruCache::new(cap),
                used_bytes: 0,
                max_bytes: max_bytes.max(1024 * 1024),
            })),
        }
    }

    pub fn get(&self, key: &CacheKey) -> Option<Arc<Vec<u8>>> {
        let mut guard = self.inner.lock().expect("cache mutex poisoned");
        guard.lru.get(key).cloned()
    }

    pub fn insert(&self, key: CacheKey, png_bytes: Vec<u8>) -> Arc<Vec<u8>> {
        let bytes_arc = Arc::new(png_bytes);
        let item_size = bytes_arc.len();
        let mut guard = self.inner.lock().expect("cache mutex poisoned");

        if let Some(prev) = guard.lru.pop(&key) {
            guard.used_bytes = guard.used_bytes.saturating_sub(prev.len());
        }

        while guard.used_bytes + item_size > guard.max_bytes {
            if let Some((_, evicted)) = guard.lru.pop_lru() {
                guard.used_bytes = guard.used_bytes.saturating_sub(evicted.len());
            } else {
                break;
            }
        }

        if item_size <= guard.max_bytes {
            if let Some((_, evicted)) = guard.lru.push(key, bytes_arc.clone()) {
                guard.used_bytes = guard.used_bytes.saturating_sub(evicted.len());
            }
            guard.used_bytes += item_size;
        }

        bytes_arc
    }

    pub fn stats(&self) -> CacheStats {
        let guard = self.inner.lock().expect("cache mutex poisoned");
        CacheStats {
            entries: guard.lru.len(),
            used_bytes: guard.used_bytes,
            max_bytes: guard.max_bytes,
        }
    }

    pub fn invalidate_doc(&self, doc_path: &str) {
        let mut guard = self.inner.lock().expect("cache mutex poisoned");
        let keys: Vec<CacheKey> = guard
            .lru
            .iter()
            .filter(|(k, _)| k.doc_path == doc_path)
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            if let Some(evicted) = guard.lru.pop(&key) {
                guard.used_bytes = guard.used_bytes.saturating_sub(evicted.len());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_oldest_entries_when_byte_budget_exceeded() {
        let cache = PageRenderCache::new(100, 1024 * 1024); // 1 MB budget
        let chunk = vec![0u8; 400 * 1024]; // 400 KB

        let k1 = CacheKey { doc_path: "a.pdf".into(), page_index: 0, target_width: 800 };
        let k2 = CacheKey { doc_path: "a.pdf".into(), page_index: 1, target_width: 800 };
        let k3 = CacheKey { doc_path: "a.pdf".into(), page_index: 2, target_width: 800 };

        cache.insert(k1.clone(), chunk.clone());
        cache.insert(k2.clone(), chunk.clone());
        cache.insert(k3.clone(), chunk);

        assert!(cache.get(&k1).is_none());
        assert!(cache.get(&k2).is_some());
        assert!(cache.get(&k3).is_some());
        assert!(cache.stats().used_bytes <= 1024 * 1024);
    }
}
