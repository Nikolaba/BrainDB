use hnsw_rs::prelude::*;

/// Runtime HNSW graph over vector entries (ids = entry indices).
pub struct HnswIndex {
    inner: Hnsw<'static, f32, DistCosine>,
}

impl std::fmt::Debug for HnswIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HnswIndex { .. }")
    }
}

impl HnswIndex {
    pub fn new(capacity_hint: usize) -> Self {
        let max_nb_connection = 16;
        let max_layer = 16;
        let ef_construction = 200;
        let capacity = capacity_hint.max(16);
        Self {
            inner: Hnsw::<f32, DistCosine>::new(
                max_nb_connection,
                capacity,
                max_layer,
                ef_construction,
                DistCosine {},
            ),
        }
    }

    pub fn insert(&self, vector: &[f32], id: usize) {
        self.inner.insert((vector, id));
    }

    /// Returns (entry_id, cosine_distance) ordered by ascending distance.
    pub fn search(&self, query: &[f32], k: usize) -> Vec<(usize, f32)> {
        let ef = (k * 2).max(64);
        self.inner
            .search(query, k, ef)
            .into_iter()
            .map(|n| (n.d_id, n.distance))
            .collect()
    }
}
