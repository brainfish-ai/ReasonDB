//! Ingest / chunking throughput benchmarks (no LLM required).
//!
//! ```bash
//! RUSTC_WRAPPER="" cargo bench -p reasondb-ingest --bench ingest_workloads
//! ```

use std::sync::Arc;
use std::time::Duration;

use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};
use reasondb_core::store::NodeStore;
use reasondb_core::Table;
use reasondb_ingest::{
    ChunkStrategy, ChunkerConfig, IngestPipeline, NoOpReasoner, PipelineConfig, SemanticChunker,
};
use tempfile::TempDir;

fn sample_document(sections: usize) -> String {
    let mut out = String::with_capacity(sections * 400);
    out.push_str("# Benchmark Document\n\n");
    out.push_str("An AI-native document used for deterministic ingest benchmarks.\n\n");
    for i in 0..sections {
        out.push_str(&format!("## Section {i}: Topic {}\n\n", i % 11));
        out.push_str(&format!(
            "This section covers topic {i} with enough prose for markdown-aware \
             chunking. It mentions storage, search, traversal, and retrieval. \
             Keywords include redb, tantivy, BM25, beam search, and hierarchical \
             reasoning for document {i}.\n\n"
        ));
        if i % 3 == 0 {
            out.push_str(&format!("### Subsection {i}.1\n\n"));
            out.push_str("Nested content ensures the tree builder creates multi-level nodes.\n\n");
        }
    }
    out
}

fn bench_chunking(c: &mut Criterion) {
    let small = sample_document(20);
    let medium = sample_document(100);
    let large = sample_document(400);

    let chunker = SemanticChunker::new(ChunkerConfig {
        strategy: ChunkStrategy::MarkdownAware,
        target_chunk_size: 1500,
        min_chunk_size: 500,
        max_chunk_size: 3000,
        overlap: 100,
        detect_headings: true,
        ..ChunkerConfig::default()
    });

    let mut group = c.benchmark_group("chunking_markdown_aware");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.sample_size(40);

    group.throughput(Throughput::Bytes(small.len() as u64));
    group.bench_function("doc_20_sections", |b| {
        b.iter(|| {
            let chunks = chunker.chunk_text(black_box(&small)).unwrap();
            black_box(chunks.len());
        })
    });

    group.throughput(Throughput::Bytes(medium.len() as u64));
    group.bench_function("doc_100_sections", |b| {
        b.iter(|| {
            let chunks = chunker.chunk_text(black_box(&medium)).unwrap();
            black_box(chunks.len());
        })
    });

    group.throughput(Throughput::Bytes(large.len() as u64));
    group.bench_function("doc_400_sections", |b| {
        b.iter(|| {
            let chunks = chunker.chunk_text(black_box(&large)).unwrap();
            black_box(chunks.len());
        })
    });

    group.finish();
}

fn bench_ingest_pipeline(c: &mut Criterion) {
    let docs: Vec<String> = (0..8).map(|i| sample_document(30 + i * 5)).collect();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let mut group = c.benchmark_group("ingest_pipeline_no_llm");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(6));
    group.sample_size(15);
    group.throughput(Throughput::Elements(docs.len() as u64));

    group.bench_function("ingest_text_and_store_8_docs", |b| {
        b.to_async(&rt).iter_with_setup(
            || {
                let dir = TempDir::new().unwrap();
                let store = Arc::new(NodeStore::open(dir.path().join("ingest.redb")).unwrap());
                let table = Table::new("ingest_bench".to_string());
                store.insert_table(&table).unwrap();
                let pipeline =
                    IngestPipeline::<NoOpReasoner>::without_llm().with_config(PipelineConfig {
                        generate_summaries: false,
                        chunker: ChunkerConfig {
                            strategy: ChunkStrategy::MarkdownAware,
                            ..ChunkerConfig::default()
                        },
                        ..PipelineConfig::default()
                    });
                (dir, store, table.id.clone(), pipeline, docs.clone())
            },
            |(_dir, store, table_id, pipeline, docs)| async move {
                let mut total_nodes = 0usize;
                for (i, content) in docs.iter().enumerate() {
                    let result = pipeline
                        .ingest_text_and_store(
                            &format!("Doc {i}"),
                            &table_id,
                            content,
                            Arc::clone(&store),
                        )
                        .await
                        .unwrap();
                    total_nodes += result.nodes.len();
                }
                black_box(total_nodes);
            },
        )
    });

    group.finish();
}

criterion_group!(benches, bench_chunking, bench_ingest_pipeline);
criterion_main!(benches);
