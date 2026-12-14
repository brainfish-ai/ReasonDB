//! Gap-driven alias mining for ingest.
//!
//! After a document is summarized and BM25-indexed, optionally probe each leaf
//! section with synthetic lay-term questions. When retrieval fails to surface
//! the source section in the top-k, ask the LLM for short bridging aliases and
//! merge them into the existing `aliases` attribute (same storage/indexing as
//! summary aliases from `REASONDB_INGEST_ALIASES`).
//!
//! The question generator sees only section title + body text — never eval
//! fixtures or gold questions.

use std::collections::{HashMap, HashSet};

use futures::future::join_all;
use tracing::{debug, info, warn};

use crate::error::Result;
use crate::llm::ReasoningEngine;
use crate::model::PageNode;
use crate::reason_config::{ReasonRetrievalConfig, ALIASES_ATTR_KEY};
use crate::rerank::{shared_reranker, RerankCandidate};
use crate::store::NodeStore;
use crate::text_index::{NodeIndexEntry, TextIndex};

/// How many leaf sections to include in one LLM batch call.
const GAP_BATCH_SIZE: usize = 8;
/// Max chars of section body sent to the LLM (title is separate).
const SECTION_TEXT_CHARS: usize = 2000;
/// BM25 candidate pool before rerank (multiple of top-k).
const BM25_CANDIDATE_MULT: usize = 4;
/// Max in-flight LLM batch calls per phase (question gen / alias gen).
const GAP_LLM_CONCURRENCY: usize = 8;

/// Counters for gap-driven alias mining (logged + Prometheus).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GapAliasStats {
    pub questions_generated: usize,
    pub gaps_found: usize,
    pub aliases_added: usize,
    pub nodes_probed: usize,
    pub nodes_with_gaps: usize,
}

impl GapAliasStats {
    /// Merge another document's stats into this aggregate.
    pub fn merge(&mut self, other: &GapAliasStats) {
        self.questions_generated += other.questions_generated;
        self.gaps_found += other.gaps_found;
        self.aliases_added += other.aliases_added;
        self.nodes_probed += other.nodes_probed;
        self.nodes_with_gaps += other.nodes_with_gaps;
    }
}

/// Run gap-driven alias mining for one document.
///
/// No-op when `config.gap_aliases` is false. Requires the document's leaves to
/// already be present in `text_index` (call after the initial BM25 index).
pub async fn mine_gap_aliases<R: ReasoningEngine>(
    store: &NodeStore,
    text_index: &TextIndex,
    reasoner: &R,
    document_id: &str,
    table_id: &str,
    tags: &[String],
    config: &ReasonRetrievalConfig,
) -> Result<GapAliasStats> {
    if !config.gap_aliases {
        return Ok(GapAliasStats::default());
    }

    reasoner.usage_set_phase("ingest");

    let nodes = store.get_nodes_for_document(document_id)?;
    let leaves: Vec<&PageNode> = nodes
        .iter()
        .filter(|n| n.is_leaf() && n.content.as_ref().is_some_and(|c| !c.trim().is_empty()))
        .collect();

    if leaves.is_empty() {
        debug!(document_id, "gap alias mining: no leaf nodes");
        return Ok(GapAliasStats::default());
    }

    // node_id -> BM25/rerank text (title + summary + existing aliases + body)
    let indexed_text: HashMap<String, String> = leaves
        .iter()
        .map(|n| (n.id.clone(), leaf_index_text(n)))
        .collect();

    let mut stats = GapAliasStats {
        nodes_probed: leaves.len(),
        ..Default::default()
    };

    // --- Phase 1: batch-generate synthetic questions ---
    let mut questions_by_node: HashMap<String, Vec<String>> = HashMap::new();
    let question_batches: Vec<Vec<(String, String, String)>> = leaves
        .chunks(GAP_BATCH_SIZE)
        .map(|chunk| {
            chunk
                .iter()
                .map(|n| {
                    let body = n
                        .content
                        .as_deref()
                        .unwrap_or("")
                        .chars()
                        .take(SECTION_TEXT_CHARS)
                        .collect::<String>();
                    (n.id.clone(), n.title.clone(), body)
                })
                .collect()
        })
        .collect();
    let per_node = config.gap_questions_per_node;
    let mut question_results = Vec::with_capacity(question_batches.len());
    for window in question_batches.chunks(GAP_LLM_CONCURRENCY) {
        question_results.extend(
            join_all(
                window
                    .iter()
                    .map(|sections| reasoner.generate_gap_questions(sections, per_node)),
            )
            .await,
        );
    }
    for res in question_results {
        match res {
            Ok(items) => {
                for item in items {
                    if item.questions.is_empty() {
                        continue;
                    }
                    stats.questions_generated += item.questions.len();
                    questions_by_node.insert(item.node_id, item.questions);
                }
            }
            Err(e) => {
                warn!(error = %e, "gap question generation failed for batch; skipping");
            }
        }
    }

    if questions_by_node.is_empty() {
        info!(
            document_id,
            nodes = leaves.len(),
            "gap alias mining: no questions generated"
        );
        return Ok(stats);
    }

    // --- Phase 2: probe retrieval; collect vocabulary gaps ---
    // (node_id, title, body, failing_question)
    let mut gaps: Vec<(String, String, String, String)> = Vec::new();
    let mut nodes_with_gap: HashSet<String> = HashSet::new();

    for leaf in &leaves {
        let Some(questions) = questions_by_node.get(&leaf.id) else {
            continue;
        };
        let body = leaf
            .content
            .as_deref()
            .unwrap_or("")
            .chars()
            .take(SECTION_TEXT_CHARS)
            .collect::<String>();

        for q in questions {
            if section_in_top_k(
                text_index,
                &indexed_text,
                q,
                table_id,
                &leaf.id,
                config.gap_top_k,
            ) {
                continue;
            }
            stats.gaps_found += 1;
            nodes_with_gap.insert(leaf.id.clone());
            gaps.push((leaf.id.clone(), leaf.title.clone(), body.clone(), q.clone()));
        }
    }
    stats.nodes_with_gaps = nodes_with_gap.len();

    if gaps.is_empty() {
        info!(
            document_id,
            questions = stats.questions_generated,
            nodes = stats.nodes_probed,
            "gap alias mining: no vocabulary gaps"
        );
        return Ok(stats);
    }

    // --- Phase 3: batch-generate bridging aliases for gaps ---
    let mut aliases_by_node: HashMap<String, Vec<String>> = HashMap::new();
    let gap_batches: Vec<&[(String, String, String, String)]> =
        gaps.chunks(GAP_BATCH_SIZE).collect();
    let mut alias_results = Vec::with_capacity(gap_batches.len());
    for window in gap_batches.chunks(GAP_LLM_CONCURRENCY) {
        alias_results.extend(
            join_all(
                window
                    .iter()
                    .map(|chunk| reasoner.generate_gap_aliases(chunk)),
            )
            .await,
        );
    }
    for res in alias_results {
        match res {
            Ok(items) => {
                for item in items {
                    if item.aliases.is_empty() {
                        continue;
                    }
                    aliases_by_node
                        .entry(item.node_id)
                        .or_default()
                        .extend(item.aliases);
                }
            }
            Err(e) => {
                warn!(error = %e, "gap alias generation failed for batch; skipping");
            }
        }
    }

    if aliases_by_node.is_empty() {
        info!(
            document_id,
            gaps = stats.gaps_found,
            "gap alias mining: LLM returned no aliases for gaps"
        );
        return Ok(stats);
    }

    // --- Phase 4: persist merged aliases and re-index the document ---
    let mut any_updated = false;
    for node in &nodes {
        let Some(new_aliases) = aliases_by_node.get(&node.id) else {
            continue;
        };
        let mut fresh = store.get_node(&node.id)?.ok_or_else(|| {
            crate::error::ReasonError::Internal(format!("node {} missing during gap mine", node.id))
        })?;

        let existing = fresh
            .metadata
            .attributes
            .get(ALIASES_ATTR_KEY)
            .cloned()
            .unwrap_or_default();
        let (merged, added) = merge_alias_strings(&existing, new_aliases);
        if added == 0 {
            continue;
        }
        stats.aliases_added += added;
        fresh
            .metadata
            .attributes
            .insert(ALIASES_ATTR_KEY.to_string(), merged);
        store.update_node(&fresh)?;
        any_updated = true;
    }

    if any_updated {
        text_index.delete_document(document_id)?;
        reindex_document_nodes(text_index, store, document_id, table_id, tags)?;
    }

    info!(
        document_id,
        questions = stats.questions_generated,
        gaps = stats.gaps_found,
        aliases = stats.aliases_added,
        nodes_with_gaps = stats.nodes_with_gaps,
        "gap alias mining complete"
    );

    Ok(stats)
}

/// Merge new aliases into an existing `" | "`-joined attribute string.
/// Returns `(merged_string, count_of_newly_added)`.
pub fn merge_alias_strings(existing: &str, new_aliases: &[String]) -> (String, usize) {
    let mut seen: HashSet<String> = HashSet::new();
    let mut ordered: Vec<String> = Vec::new();

    for part in existing.split('|').map(str::trim).filter(|s| !s.is_empty()) {
        let key = part.to_lowercase();
        if seen.insert(key) {
            ordered.push(part.to_string());
        }
    }

    let before = ordered.len();
    for alias in new_aliases {
        let trimmed = alias.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            ordered.push(trimmed.to_string());
        }
    }

    let added = ordered.len().saturating_sub(before);
    (ordered.join(" | "), added)
}

fn leaf_index_text(node: &PageNode) -> String {
    let content = node.content.as_deref().unwrap_or("");
    let aliases = node
        .metadata
        .attributes
        .get(ALIASES_ATTR_KEY)
        .map(|s| s.as_str())
        .unwrap_or("");
    match (node.summary.is_empty(), aliases.is_empty()) {
        (true, true) => format!("{}\n{}", node.title, content),
        (false, true) => format!("{}\n{}\n{}", node.title, node.summary, content),
        (true, false) => format!("{}\n{}\n{}", node.title, aliases, content),
        (false, false) => format!("{}\n{}\n{}\n{}", node.title, node.summary, aliases, content),
    }
}

/// Replace everything except letters/digits with spaces (safe for the BM25 query parser).
fn plain_words(query: &str) -> String {
    query
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// BM25 + local reranker candidate stage (no answer generation).
/// Returns true when `source_node_id` appears in the reranked top-k.
fn section_in_top_k(
    text_index: &TextIndex,
    indexed_text: &HashMap<String, String>,
    query: &str,
    table_id: &str,
    source_node_id: &str,
    top_k: usize,
) -> bool {
    let limit = top_k.saturating_mul(BM25_CANDIDATE_MULT).max(top_k);
    // The tantivy query parser rejects punctuation such as apostrophes ("I'm"), so
    // probe with a plain-word version of the question. Otherwise every such question
    // would be miscounted as a vocabulary gap.
    let plain = plain_words(query);
    let bm25 = match text_index.search(&plain, limit, Some(table_id)) {
        Ok(hits) => hits,
        Err(e) => {
            warn!(error = %e, query, "gap probe BM25 search failed");
            return false;
        }
    };
    if bm25.is_empty() {
        return false;
    }

    // Fast path: if BM25 already has the source in top-k, skip rerank.
    if bm25.iter().take(top_k).any(|h| h.node_id == source_node_id) {
        return true;
    }

    let candidates: Vec<RerankCandidate> =
        bm25.iter()
            .map(|h| {
                let text = indexed_text.get(&h.node_id).cloned().unwrap_or_else(|| {
                    format!("{}\n{}", h.title, h.snippet.as_deref().unwrap_or(""))
                });
                RerankCandidate {
                    id: h.node_id.clone(),
                    text,
                }
            })
            .collect();

    let scores = shared_reranker().score(query, &candidates);
    scores
        .into_iter()
        .take(top_k)
        .any(|s| s.id == source_node_id)
}

fn reindex_document_nodes(
    text_index: &TextIndex,
    store: &NodeStore,
    document_id: &str,
    table_id: &str,
    tags: &[String],
) -> Result<()> {
    let nodes = store.get_nodes_for_document(document_id)?;
    let enriched: Vec<(String, String, String)> = nodes
        .iter()
        .filter(|n| n.content.as_ref().is_some_and(|c| !c.is_empty()))
        .map(|n| (n.id.clone(), n.title.clone(), leaf_index_text(n)))
        .collect();

    let entries: Vec<NodeIndexEntry<'_>> = enriched
        .iter()
        .map(|(node_id, title, content)| NodeIndexEntry {
            document_id,
            node_id,
            table_id,
            title,
            content,
            tags,
        })
        .collect();

    text_index.index_nodes_bulk(&entries)?;
    text_index.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_strips_punctuation_that_breaks_the_query_parser() {
        assert_eq!(
            plain_words("If I'm still disabled, could I get benefits?"),
            "If I m still disabled could I get benefits"
        );
    }
    use crate::llm::{
        GapAliasesItem, GapQuestionsItem, NodeSummary, ReasoningEngine, SummarizationContext,
        TraversalDecision, VerificationResult,
    };
    use crate::model::{Document, PageNode, Table};
    use crate::query_decomposer::{DomainContext, SubQuery};
    use async_trait::async_trait;
    use tempfile::tempdir;

    #[test]
    fn merge_aliases_dedupes_case_insensitively() {
        let (merged, added) = merge_alias_strings(
            "occupation | sport",
            &[
                "pastime".into(),
                "Occupation".into(),
                "dangerous activities".into(),
            ],
        );
        assert_eq!(added, 2);
        assert!(merged.contains("pastime"));
        assert!(merged.contains("dangerous activities"));
        assert_eq!(merged.matches("occupation").count(), 1);
    }

    #[test]
    fn merge_into_empty_existing() {
        let (merged, added) = merge_alias_strings("", &["a".into(), "b".into()]);
        assert_eq!(added, 2);
        assert_eq!(merged, "a | b");
    }

    /// Test-local reasoner that returns canned gap questions/aliases.
    #[derive(Clone)]
    struct GapMockReasoner {
        questions: HashMap<String, Vec<String>>,
        aliases: HashMap<String, Vec<String>>,
    }

    #[async_trait]
    impl ReasoningEngine for GapMockReasoner {
        async fn decide_next_step(
            &self,
            _query: &str,
            _current_context: &str,
            _candidates: &[NodeSummary],
            _max_selections: usize,
        ) -> crate::error::Result<Vec<TraversalDecision>> {
            Ok(vec![])
        }

        async fn verify_answer(
            &self,
            _query: &str,
            _content: &str,
        ) -> crate::error::Result<VerificationResult> {
            Ok(VerificationResult {
                is_relevant: false,
                confidence: 0.0,
                is_sufficient: None,
            })
        }

        async fn summarize(
            &self,
            _content: &str,
            _context: &SummarizationContext,
        ) -> crate::error::Result<String> {
            Ok(String::new())
        }

        fn name(&self) -> &str {
            "gap-mock"
        }

        async fn generate_gap_questions(
            &self,
            sections: &[(String, String, String)],
            _questions_per_node: usize,
        ) -> crate::error::Result<Vec<GapQuestionsItem>> {
            Ok(sections
                .iter()
                .filter_map(|(id, _, _)| {
                    self.questions.get(id).map(|qs| GapQuestionsItem {
                        node_id: id.clone(),
                        questions: qs.clone(),
                    })
                })
                .collect())
        }

        async fn generate_gap_aliases(
            &self,
            gaps: &[(String, String, String, String)],
        ) -> crate::error::Result<Vec<GapAliasesItem>> {
            let mut out = Vec::new();
            let mut seen = HashSet::new();
            for (id, _, _, _) in gaps {
                if !seen.insert(id.clone()) {
                    continue;
                }
                if let Some(aliases) = self.aliases.get(id) {
                    out.push(GapAliasesItem {
                        node_id: id.clone(),
                        aliases: aliases.clone(),
                    });
                }
            }
            Ok(out)
        }

        async fn decompose_query(
            &self,
            query: &str,
            _domain_context: Option<&DomainContext>,
        ) -> crate::error::Result<Vec<SubQuery>> {
            Ok(vec![SubQuery {
                text: query.to_string(),
                rationale: "mock".into(),
            }])
        }
    }

    #[tokio::test]
    async fn mines_aliases_only_when_retrieval_misses() {
        let dir = tempdir().unwrap();
        let store = NodeStore::open(dir.path().join("store.redb")).unwrap();
        let text_index = TextIndex::open(dir.path().join("idx")).unwrap();

        let table = Table::new("Insurance".into());
        store.insert_table(&table).unwrap();
        let mut doc = Document::new("PDS".into(), &table.id);
        store.insert_document(&doc).unwrap();

        // Leaf A: wording that BM25 will match for its own question.
        let mut leaf_hit = PageNode::new_leaf(
            doc.id.clone(),
            "Waiting Period".into(),
            "The waiting period for income protection begins on the cover start date.".into(),
            "Waiting period rules for income protection.".into(),
            1,
        );

        // Leaf B: technical wording; synthetic question uses lay terms with no BM25 overlap.
        let mut leaf_miss = PageNode::new_leaf(
            doc.id.clone(),
            "Hazardous Activities Exclusion".into(),
            "Benefits are not payable for claims arising from an occupation, sport or pastime \
             the insurer considers hazardous."
                .into(),
            "Exclusion for hazardous occupation, sport or pastime.".into(),
            1,
        );

        // Decoy leaves so top-k is not trivially the whole index.
        let decoys: Vec<PageNode> = (0..6)
            .map(|i| {
                PageNode::new_leaf(
                    doc.id.clone(),
                    format!("Premium Schedule {i}"),
                    format!(
                        "Premium rates for age band {i} and smoking status are shown in the table."
                    ),
                    format!("Premium rates band {i}."),
                    1,
                )
            })
            .collect();

        let mut root = PageNode::new(doc.id.clone(), "Root".into(), Some("Policy".into()), 0);
        root.children_ids = std::iter::once(leaf_hit.id.clone())
            .chain(std::iter::once(leaf_miss.id.clone()))
            .chain(decoys.iter().map(|d| d.id.clone()))
            .collect();
        leaf_hit.parent_id = Some(root.id.clone());
        leaf_miss.parent_id = Some(root.id.clone());
        let mut decoys = decoys;
        for d in &mut decoys {
            d.parent_id = Some(root.id.clone());
        }
        doc.root_node_id = root.id.clone();
        store.update_document(&doc).unwrap();

        let mut all_nodes = vec![root, leaf_hit.clone(), leaf_miss.clone()];
        all_nodes.extend(decoys.clone());
        store.insert_nodes(&all_nodes).unwrap();

        // Index leaves (no gap aliases yet).
        let tags: Vec<String> = vec![];
        for n in std::iter::once(&leaf_hit)
            .chain(std::iter::once(&leaf_miss))
            .chain(decoys.iter())
        {
            let text = leaf_index_text(n);
            text_index
                .index_node(&doc.id, &n.id, &table.id, &n.title, &text, &tags)
                .unwrap();
        }
        text_index.commit().unwrap();

        let mut questions = HashMap::new();
        questions.insert(
            leaf_hit.id.clone(),
            vec!["What is the waiting period for income protection?".into()],
        );
        // Zero lexical overlap with "occupation, sport or pastime" / hazardous.
        questions.insert(
            leaf_miss.id.clone(),
            vec!["Am I covered if I go skydiving or bungee jumping on weekends?".into()],
        );

        let mut aliases = HashMap::new();
        aliases.insert(
            leaf_miss.id.clone(),
            vec![
                "dangerous activities".into(),
                "risky hobbies".into(),
                "extreme sports".into(),
            ],
        );

        let reasoner = GapMockReasoner { questions, aliases };
        // top_k=1: in a tiny fixture both leaves can appear in BM25 top-5 via weak
        // OR matches ("cover"/"covered"); require rank #1 so the lay question is a gap.
        let cfg = ReasonRetrievalConfig {
            gap_aliases: true,
            gap_questions_per_node: 1,
            gap_top_k: 1,
            ..Default::default()
        };

        let stats = mine_gap_aliases(
            &store,
            &text_index,
            &reasoner,
            &doc.id,
            &table.id,
            &tags,
            &cfg,
        )
        .await
        .unwrap();

        assert_eq!(stats.questions_generated, 2);
        assert!(
            stats.gaps_found >= 1,
            "lay question should miss technical leaf; stats={stats:?}"
        );
        assert!(stats.aliases_added >= 1);
        assert_eq!(stats.nodes_with_gaps, 1);

        let updated = store.get_node(&leaf_miss.id).unwrap().unwrap();
        let stored = updated
            .metadata
            .attributes
            .get(ALIASES_ATTR_KEY)
            .cloned()
            .unwrap_or_default();
        assert!(
            stored.to_lowercase().contains("dangerous"),
            "expected gap alias on miss leaf, got {stored:?}"
        );

        // Hit leaf should not gain aliases when retrieval already succeeds.
        let hit_updated = store.get_node(&leaf_hit.id).unwrap().unwrap();
        assert!(
            !hit_updated
                .metadata
                .attributes
                .contains_key(ALIASES_ATTR_KEY),
            "successful retrieval must not add aliases"
        );
    }

    #[tokio::test]
    async fn disabled_flag_is_noop() {
        let dir = tempdir().unwrap();
        let store = NodeStore::open(dir.path().join("store.redb")).unwrap();
        let text_index = TextIndex::open(dir.path().join("idx")).unwrap();
        let reasoner = GapMockReasoner {
            questions: HashMap::new(),
            aliases: HashMap::new(),
        };
        let cfg = ReasonRetrievalConfig {
            gap_aliases: false,
            ..Default::default()
        };
        let stats = mine_gap_aliases(&store, &text_index, &reasoner, "doc", "tbl", &[], &cfg)
            .await
            .unwrap();
        assert_eq!(stats, GapAliasStats::default());
    }
}
