use std::time::Instant;

use BrainDB_NEW::database::state::Database;

fn build_collection(n: usize) -> Database {
    let mut db = Database::new("perf".into());
    db.create_vector_collection_no_wal("emb".into(), 128)
        .unwrap();

    for i in 0..n {
        let mut v = vec![0.0f32; 128];
        v[i % 128] = 1.0;
        v[(i / 128) % 128] = 0.5;
        db.insert_vector_no_wal("emb", None, None, v).unwrap();
    }
    db
}

#[test]
fn hnsw_knn_under_50ms_on_100k_dim128() {
    // Full acceptance size only in release; debug uses a smaller corpus.
    #[cfg(debug_assertions)]
    let n = 5_000usize;
    #[cfg(not(debug_assertions))]
    let n = 100_000usize;

    let db = build_collection(n);

    let query = {
        let mut q = vec![0.0f32; 128];
        q[0] = 1.0;
        q[1] = 0.5;
        q
    };

    let _ = db.find_similar_vectors("emb", &query, Some(10)).unwrap();

    let start = Instant::now();
    const N: u32 = 50;
    for _ in 0..N {
        let hits = db.find_similar_vectors("emb", &query, Some(10)).unwrap();
        assert_eq!(hits.len(), 10);
    }
    let avg = start.elapsed() / N;
    eprintln!(
        "HNSW kNN avg over {N} runs on {n} x dim128: {:?} ({:.3} ms)",
        avg,
        avg.as_secs_f64() * 1000.0
    );

    #[cfg(not(debug_assertions))]
    assert!(
        avg.as_secs_f64() * 1000.0 < 50.0,
        "expected < 50ms, got {:?}",
        avg
    );
}
