//! ReasonDB core workload benchmarks (redb, Tantivy, tree traversal).
//!
//! Runs without external LLM API keys — traversal uses [`MockReasoner`].
//!
//! ```bash
//! RUSTC_WRAPPER="" cargo bench -p reasondb-core --bench core_workloads
//! ```

use std::sync::Arc;
use std::time::Duration;

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use reasondb_core::engine::{SearchConfig, SearchEngine};
use reasondb_core::llm::MockReasoner;
use reasondb_core::model::{Document, PageNode, Table};
use reasondb_core::store::NodeStore;
use reasondb_core::text_index::{NodeIndexEntry, TextIndex};
use tempfile::TempDir;

const NODE_COUNT: usize = 2_000;
const FANOUT: usize = 8;
const SEARCH_QUERIES: &[&str] = &[
    "storage engine ACID transactions",
    "full text search BM25 ranking",
    "hierarchical tree traversal beam",
    "document ingestion chunking pipeline",
    "relations between policy sections",
];

fn build_corpus_markdown(sections: usize) -> Vec<(String, String)> {
    (0..sections)
        .map(|i| {
            let title = format!("Section {i}: Topic {}", i % 17);
            let content = format!(
                "{title}\n\nThis section discusses topic {i} covering storage, \
                 search, traversal, and retrieval patterns. Keywords: redb, tantivy, \
                 beam search, hierarchical reasoning, document {i}, chunk {i}. \
                 Additional context about ACID guarantees, BM25 scoring, and \
                 parallel branch exploration for query {i}."
            );
            (title, content)
        })
        .collect()
}

/// Build a synthetic tree: root → level-1 branches → leaves.
fn seed_tree_store(store: &NodeStore, table_id: &str, leaf_count: usize) -> (String, String) {
    let mut doc = Document::new("Benchmark Corpus".to_string(), table_id);
    let mut root = PageNode::new_root(doc.id.clone(), "Benchmark Corpus".to_string());
    root.set_summary("Root of the synthetic benchmark document tree.".to_string());

    let mut all_nodes = Vec::with_capacity(leaf_count + leaf_count / FANOUT + 2);
    let mut branches = Vec::new();

    let branch_count = (leaf_count / FANOUT).max(1);
    for b in 0..branch_count {
        let mut branch = PageNode::new(
            doc.id.clone(),
            format!("Branch {b}"),
            Some(format!(
                "Summary for branch {b} covering topics {}-{}",
                b * FANOUT,
                (b + 1) * FANOUT
            )),
            1,
        );
        branch.set_parent(root.id.clone());
        root.add_child(branch.id.clone());
        branches.push(branch);
    }

    for i in 0..leaf_count {
        let branch_idx = i % branches.len();
        let (title, content) = {
            let corpus = build_corpus_markdown(1);
            let mut t = corpus[0].0.clone();
            t = format!("{t} #{i}");
            let c = format!("{} unique_token_{i}", corpus[0].1);
            (t, c)
        };
        let mut leaf = PageNode::new_leaf(
            doc.id.clone(),
            title,
            content.clone(),
            format!("Leaf summary {i}: {}", &content[..content.len().min(80)]),
            2,
        );
        leaf.set_parent(branches[branch_idx].id.clone());
        branches[branch_idx].add_child(leaf.id.clone());
        all_nodes.push(leaf);
    }

    let root_id = root.id.clone();
    let doc_id = doc.id.clone();
    doc.root_node_id = root_id.clone();
    doc.total_nodes = 1 + branches.len() + all_nodes.len();
    doc.max_depth = 2;

    all_nodes.extend(branches);
    all_nodes.push(root);

    store.insert_document(&doc).unwrap();
    store.insert_nodes(&all_nodes).unwrap();

    (doc_id, root_id)
}

fn bench_redb_node_ops(c: &mut Criterion) {
    let dir = TempDir::new().unwrap();
    let store = NodeStore::open(dir.path().join("nodes.redb")).unwrap();
    let table = Table::new("bench".to_string());
    store.insert_table(&table).unwrap();
    let (_doc_id, root_id) = seed_tree_store(&store, &table.id, NODE_COUNT);
    let root = store.get_node_required(&root_id).unwrap();
    let children = store.get_children(&root).unwrap();
    let sample_ids: Vec<String> = children
        .iter()
        .flat_map(|b| b.children_ids.iter().cloned())
        .take(64)
        .collect();

    let mut group = c.benchmark_group("redb_nodes");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.sample_size(50);

    group.bench_function("get_node", |b| {
        let id = sample_ids[0].clone();
        b.iter(|| {
            let node = store.get_node(black_box(&id)).unwrap();
            black_box(node);
        })
    });

    group.throughput(Throughput::Elements(sample_ids.len() as u64));
    group.bench_function("get_nodes_by_ids_batch64", |b| {
        b.iter(|| {
            let nodes = store.get_nodes_by_ids(black_box(&sample_ids)).unwrap();
            black_box(nodes);
        })
    });

    group.throughput(Throughput::Elements(children.len() as u64));
    group.bench_function("get_children_root", |b| {
        b.iter(|| {
            let kids = store.get_children(black_box(&root)).unwrap();
            black_box(kids);
        })
    });

    let branch = &children[0];
    group.throughput(Throughput::Elements(branch.children_ids.len() as u64));
    group.bench_function("get_children_branch", |b| {
        b.iter(|| {
            let kids = store.get_children(black_box(branch)).unwrap();
            black_box(kids);
        })
    });

    group.bench_function("insert_nodes_batch100", |b| {
        let mut counter = 0u64;
        b.iter(|| {
            counter += 1;
            let mut batch = Vec::with_capacity(100);
            for i in 0..100 {
                let node = PageNode::new(
                    format!("tmp_doc_{counter}"),
                    format!("tmp-{counter}-{i}"),
                    Some("bench insert".into()),
                    0,
                );
                batch.push(node);
            }
            store.insert_nodes(black_box(&batch)).unwrap();
            black_box(batch.len());
        })
    });

    group.finish();
}

fn bench_tantivy_search(c: &mut Criterion) {
    let dir = TempDir::new().unwrap();
    let index = TextIndex::open(dir.path().join("tantivy")).unwrap();
    let corpus = build_corpus_markdown(NODE_COUNT);
    let tags = vec!["bench".to_string(), "corpus".to_string()];

    let owned_ids: Vec<String> = (0..corpus.len()).map(|i| format!("node_{i}")).collect();
    let entries: Vec<NodeIndexEntry<'_>> = corpus
        .iter()
        .zip(owned_ids.iter())
        .map(|((title, content), id)| NodeIndexEntry {
            document_id: "doc_bench",
            node_id: id,
            table_id: "tbl_bench",
            title,
            content,
            tags: &tags,
        })
        .collect();

    index.index_nodes_bulk(&entries).unwrap();
    index.commit().unwrap();

    let mut group = c.benchmark_group("tantivy_search");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(4));
    group.sample_size(80);

    for (qi, query) in SEARCH_QUERIES.iter().enumerate() {
        group.bench_with_input(BenchmarkId::new("search_top10", qi), query, |b, q| {
            b.iter(|| {
                let results = index.search(black_box(q), 10, Some("tbl_bench")).unwrap();
                black_box(results);
            })
        });
    }

    group.bench_function("search_mixed_qps_proxy", |b| {
        let mut i = 0usize;
        b.iter(|| {
            let q = SEARCH_QUERIES[i % SEARCH_QUERIES.len()];
            i += 1;
            let results = index.search(black_box(q), 10, None).unwrap();
            black_box(results);
        })
    });

    group.finish();

    // Separate indexing throughput group with a fresh index each iteration is too
    // expensive; measure bulk index of a fixed corpus into a new dir once per sample.
    let mut index_group = c.benchmark_group("tantivy_index");
    index_group.warm_up_time(Duration::from_secs(1));
    index_group.measurement_time(Duration::from_secs(5));
    index_group.sample_size(20);
    index_group.throughput(Throughput::Elements(500));
    index_group.bench_function("bulk_index_500_nodes", |b| {
        b.iter_with_setup(
            || {
                let d = TempDir::new().unwrap();
                let idx = TextIndex::open(d.path().join("idx")).unwrap();
                let corpus = build_corpus_markdown(500);
                (d, idx, corpus, tags.clone())
            },
            |(_d, idx, corpus, tags)| {
                let owned_ids: Vec<String> = (0..corpus.len()).map(|i| format!("n{i}")).collect();
                let entries: Vec<NodeIndexEntry<'_>> = corpus
                    .iter()
                    .zip(owned_ids.iter())
                    .map(|((title, content), id)| NodeIndexEntry {
                        document_id: "doc",
                        node_id: id,
                        table_id: "tbl",
                        title,
                        content,
                        tags: &tags,
                    })
                    .collect();
                idx.index_nodes_bulk(black_box(&entries)).unwrap();
                idx.commit().unwrap();
                black_box(entries.len());
            },
        )
    });
    index_group.finish();
}

fn bench_tree_traversal(c: &mut Criterion) {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(NodeStore::open(dir.path().join("traverse.redb")).unwrap());
    let table = Table::new("traverse".to_string());
    store.insert_table(&table).unwrap();
    let (_doc_id, root_id) = seed_tree_store(&store, &table.id, 512);

    let reasoner = Arc::new(
        MockReasoner::new()
            .with_select_count(2)
            .with_always_relevant(true)
            .with_confidence(0.85),
    );
    let engine = SearchEngine::with_config(
        Arc::clone(&store),
        reasoner,
        SearchConfig {
            beam_width: 3,
            max_depth: 4,
            max_results: 5,
            min_confidence: 0.2,
            parallel_branches: true,
            include_path: true,
            ..Default::default()
        },
    );

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let mut group = c.benchmark_group("tree_traversal");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(5));
    group.sample_size(30);

    for (qi, query) in SEARCH_QUERIES.iter().enumerate() {
        group.bench_with_input(BenchmarkId::new("beam_search", qi), query, |b, q| {
            b.to_async(&rt).iter(|| async {
                let response = engine
                    .search(black_box(q), black_box(&root_id))
                    .await
                    .unwrap();
                black_box(response);
            })
        });
    }

    group.finish();
}

#[cfg(feature = "reranker")]
fn bench_rerank_60_candidates(c: &mut Criterion) {
    use reasondb_core::{shared_reranker, RerankCandidate};

    let reranker = shared_reranker();
    let query = "waiting period for income protection disability benefits";
    let candidates: Vec<RerankCandidate> = (0..60)
        .map(|i| RerankCandidate {
            id: format!("n{i}"),
            text: format!(
                "Section {i}: insurance policy language about waiting periods, \
                 income protection, total and permanent disability, exclusions, \
                 premium rates, and claim procedures. Token {i}."
            ),
        })
        .collect();
    // Warm-up / force model load outside the timed loop.
    let _ = reranker.score(query, &candidates);

    let mut group = c.benchmark_group("rerank_cpu");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(8));
    group.sample_size(20);
    group.throughput(Throughput::Elements(60));
    group.bench_function("score_60_candidates", |b| {
        b.iter(|| {
            let scores = reranker.score(black_box(query), black_box(&candidates));
            black_box(scores);
        })
    });
    group.finish();
}

#[cfg(feature = "reranker")]
criterion_group!(
    benches,
    bench_redb_node_ops,
    bench_tantivy_search,
    bench_tree_traversal,
    bench_rerank_60_candidates
);

#[cfg(not(feature = "reranker"))]
criterion_group!(
    benches,
    bench_redb_node_ops,
    bench_tantivy_search,
    bench_tree_traversal
);
criterion_main!(benches);
