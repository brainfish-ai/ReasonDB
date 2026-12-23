//! Gap-driven alias mining for ingest.
//!
//! After a document is summarized and BM25-indexed, optionally probe each leaf
//! section with synthetic lay-term questions. When BM25 fails to surface the
//! source section in a candidate pool (a true lexical/vocabulary miss), ask the
//! LLM for short bridging aliases and merge a filtered subset into the existing
//! `aliases` attribute (same storage/indexing as summary aliases from
//! `REASONDB_INGEST_ALIASES`).
//!
//! Filters keep aliases high-signal: novelty against title/summary/body, per-node
//! caps, and rejection of high document-frequency / generic terms that pollute
//! BM25 and hurt out-of-corpus abstention.
//!
//! The question generator sees only section title + body text — never eval
//! fixtures or gold questions.

use std::collections::{HashMap, HashSet};

use futures::future::join_all;
use tracing::{debug, info, warn};

use crate::error::Result;
use crate::llm::ReasoningEngine;
use crate::model::PageNode;
use crate::query_filter::extract_query_terms;
use crate::reason_config::{ReasonRetrievalConfig, ALIASES_ATTR_KEY};
use crate::store::NodeStore;
use crate::text_index::{NodeIndexEntry, TextIndex};

/// How many leaf sections to include in one LLM batch call.
const GAP_BATCH_SIZE: usize = 8;
/// Max chars of section body sent to the LLM (title is separate).
const SECTION_TEXT_CHARS: usize = 2000;
/// Max in-flight LLM batch calls per phase (question gen / alias gen).
const GAP_LLM_CONCURRENCY: usize = 8;
/// Reject aliases with more than this many whitespace-separated tokens.
const MAX_ALIAS_TOKENS: usize = 6;
/// Reject single-token aliases shorter than this (after trim).
const MIN_SINGLE_TOKEN_CHARS: usize = 4;

/// Counters for gap-driven alias mining (logged + Prometheus).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GapAliasStats {
    pub questions_generated: usize,
    pub gaps_found: usize,
    pub aliases_added: usize,
    pub nodes_probed: usize,
    pub nodes_with_gaps: usize,
    /// Leaves skipped for being below `gap_min_section_chars`.
    pub nodes_skipped_short: usize,
}

impl GapAliasStats {
    /// Merge another document's stats into this aggregate.
    pub fn merge(&mut self, other: &GapAliasStats) {
        self.questions_generated += other.questions_generated;
        self.gaps_found += other.gaps_found;
        self.aliases_added += other.aliases_added;
        self.nodes_probed += other.nodes_probed;
        self.nodes_with_gaps += other.nodes_with_gaps;
        self.nodes_skipped_short += other.nodes_skipped_short;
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
    let all_leaves: Vec<&PageNode> = nodes
        .iter()
        .filter(|n| n.is_leaf() && n.content.as_ref().is_some_and(|c| !c.trim().is_empty()))
        .collect();

    let min_chars = config.gap_min_section_chars;
    let mut skipped_short = 0usize;
    let leaves: Vec<&PageNode> = all_leaves
        .iter()
        .copied()
        .filter(|n| {
            let len = n.content.as_deref().unwrap_or("").chars().count();
            if len < min_chars {
                skipped_short += 1;
                false
            } else {
                true
            }
        })
        .collect();

    if leaves.is_empty() {
        debug!(
            document_id,
            skipped_short, "gap alias mining: no eligible leaf nodes"
        );
        return Ok(GapAliasStats {
            nodes_skipped_short: skipped_short,
            ..Default::default()
        });
    }

    // node_id -> BM25 text (title + summary + existing aliases + body)
    let indexed_text: HashMap<String, String> = all_leaves
        .iter()
        .map(|n| (n.id.clone(), leaf_index_text(n)))
        .collect();

    // Stemmed-term document frequency across all leaves in this document.
    let (term_df, leaf_count) = build_leaf_term_df(&all_leaves);

    let mut stats = GapAliasStats {
        nodes_probed: leaves.len(),
        nodes_skipped_short: skipped_short,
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

    // --- Phase 2: probe BM25; collect true vocabulary gaps (one trigger per node) ---
    // (node_id, title, body, failing_question)
    let mut gaps: Vec<(String, String, String, String)> = Vec::new();
    let mut nodes_with_gap: HashSet<String> = HashSet::new();
    let bm25_pool = config.gap_bm25_pool.max(config.gap_top_k);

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
            if section_in_bm25_pool(text_index, q, table_id, &leaf.id, bm25_pool) {
                continue;
            }
            stats.gaps_found += 1;
            // Only one alias-generation trigger per node keeps ingest LLM cost down
            // and avoids stacking near-duplicate paraphrases from sibling questions.
            if nodes_with_gap.insert(leaf.id.clone()) {
                gaps.push((leaf.id.clone(), leaf.title.clone(), body.clone(), q.clone()));
            }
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

    // --- Phase 4: filter, persist merged aliases, and re-index the document ---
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
        let indexed = indexed_text
            .get(&node.id)
            .cloned()
            .unwrap_or_else(|| leaf_index_text(&fresh));
        let filtered = select_gap_aliases(
            new_aliases,
            &existing,
            &indexed,
            &term_df,
            leaf_count,
            config.gap_max_aliases_per_node,
            config.gap_max_df_fraction,
        );
        if filtered.is_empty() {
            continue;
        }
        let (merged, added) = merge_alias_strings(&existing, &filtered);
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
        skipped_short = stats.nodes_skipped_short,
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

/// Keep only novel, low-DF, short-phrase aliases — capped per node.
///
/// Rejects candidates that:
/// - are empty, sentence-like, or ultra-short single tokens
/// - are already present in `existing_attr` (case-insensitive)
/// - have no stemmed terms outside title/summary/body/existing aliases
/// - contain a content term whose leaf DF exceeds `max_df_fraction`
pub fn select_gap_aliases(
    candidates: &[String],
    existing_attr: &str,
    indexed_text: &str,
    term_df: &HashMap<String, usize>,
    leaf_count: usize,
    max_aliases: usize,
    max_df_fraction: f32,
) -> Vec<String> {
    if max_aliases == 0 || candidates.is_empty() {
        return Vec::new();
    }

    let mut seen_existing: HashSet<String> = existing_attr
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect();
    let indexed_terms: HashSet<String> = extract_query_terms(indexed_text).into_iter().collect();
    let max_df = ((leaf_count as f32) * max_df_fraction.clamp(0.0, 1.0)).ceil() as usize;
    let max_df = max_df.max(1);

    let mut out: Vec<String> = Vec::new();
    for alias in candidates {
        if out.len() >= max_aliases {
            break;
        }
        let trimmed = alias.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if !seen_existing.insert(key) {
            continue;
        }
        if !alias_shape_ok(trimmed) {
            continue;
        }
        let terms = extract_query_terms(trimmed);
        if terms.is_empty() {
            continue;
        }
        // At least one stemmed term must be novel vs already-indexed text.
        if terms.iter().all(|t| indexed_terms.contains(t)) {
            continue;
        }
        // Reject aliases that hitch onto corpus-wide / document-wide terms.
        if terms
            .iter()
            .any(|t| term_df.get(t).copied().unwrap_or(0) > max_df)
        {
            continue;
        }
        out.push(trimmed.to_string());
    }
    out
}

/// Build stemmed-term → leaf-count DF for a document's leaves.
pub fn build_leaf_term_df(leaves: &[&PageNode]) -> (HashMap<String, usize>, usize) {
    let mut df: HashMap<String, usize> = HashMap::new();
    for leaf in leaves {
        let text = leaf_index_text(leaf);
        let mut seen = HashSet::new();
        for term in extract_query_terms(&text) {
            if seen.insert(term.clone()) {
                *df.entry(term).or_default() += 1;
            }
        }
    }
    (df, leaves.len())
}

fn alias_shape_ok(alias: &str) -> bool {
    let tokens: Vec<&str> = alias.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > MAX_ALIAS_TOKENS {
        return false;
    }
    if tokens.len() == 1 && tokens[0].chars().count() < MIN_SINGLE_TOKEN_CHARS {
        return false;
    }
    // Reject obvious sentence-like aliases.
    if alias.contains('?') || alias.contains('.') {
        return false;
    }
    true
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

/// True when `source_node_id` appears in the BM25 top-`pool` for `query`.
///
/// Vocabulary-gap detection uses BM25 only: a rerank miss with a BM25 hit is a
/// ranking issue, not a lexical gap, and aliasing those cases bloated the index.
fn section_in_bm25_pool(
    text_index: &TextIndex,
    query: &str,
    table_id: &str,
    source_node_id: &str,
    pool: usize,
) -> bool {
    let limit = pool.max(1);
    let plain = plain_words(query);
    let bm25 = match text_index.search(&plain, limit, Some(table_id)) {
        Ok(hits) => hits,
        Err(e) => {
            warn!(error = %e, query, "gap probe BM25 search failed");
            return false;
        }
    };
    bm25.iter().any(|h| h.node_id == source_node_id)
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

    #[test]
    fn select_rejects_already_indexed_and_high_df_terms() {
        let mut df = HashMap::new();
        // "cover" / "policy" appear in many leaves → high DF.
        df.insert("cover".into(), 50);
        df.insert("polici".into(), 40); // stem of policy
        df.insert("skydiv".into(), 1);
        df.insert("bunge".into(), 1);

        let indexed = "Hazardous Activities Exclusion\nBenefits are not payable for \
                       claims arising from an occupation, sport or pastime the insurer \
                       considers hazardous.\ncover policy";
        let selected = select_gap_aliases(
            &[
                "occupation".into(),                    // already in body
                "cover".into(),                         // high DF
                "skydiving or bungee".into(),           // novel + low DF
                "Is crypto covered under this?".into(), // sentence-like
                "x".into(),                             // too short
            ],
            "existing hobby",
            indexed,
            &df,
            100,
            3,
            0.12,
        );
        assert_eq!(selected, vec!["skydiving or bungee".to_string()]);
    }

    #[test]
    fn select_respects_per_node_cap() {
        let df = HashMap::new();
        let selected = select_gap_aliases(
            &[
                "alpha phrase".into(),
                "beta phrase".into(),
                "gamma phrase".into(),
                "delta phrase".into(),
            ],
            "",
            "unrelated section body about premiums",
            &df,
            10,
            2,
            0.5,
        );
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0], "alpha phrase");
        assert_eq!(selected[1], "beta phrase");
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

        // Decoy leaves: more than gap_bm25_pool so a weak OR match cannot
        // "find" every leaf simply by filling the pool with the whole index.
        let decoys: Vec<PageNode> = (0..24)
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
        // Deliberately zero BM25 overlap with the technical leaf (unique tokens).
        questions.insert(
            leaf_miss.id.clone(),
            vec!["Does wingsuit baselining void my weekend thrills payout?".into()],
        );

        let mut aliases = HashMap::new();
        aliases.insert(
            leaf_miss.id.clone(),
            vec![
                "dangerous activities".into(),
                "risky hobbies".into(),
                "extreme sports".into(),
                "wingsuit baselining".into(),
            ],
        );

        let reasoner = GapMockReasoner { questions, aliases };
        // Pool << index size: lay question must miss the technical leaf entirely.
        let cfg = ReasonRetrievalConfig {
            gap_aliases: true,
            gap_questions_per_node: 1,
            gap_top_k: 5,
            gap_bm25_pool: 10,
            gap_max_aliases_per_node: 3,
            gap_min_section_chars: 20,
            gap_max_df_fraction: 0.5,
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
        // Cap must bind even when the mock returns 4 candidates.
        assert!(stats.aliases_added <= 3);

        let updated = store.get_node(&leaf_miss.id).unwrap().unwrap();
        let stored = updated
            .metadata
            .attributes
            .get(ALIASES_ATTR_KEY)
            .cloned()
            .unwrap_or_default();
        assert!(
            stored.to_lowercase().contains("dangerous")
                || stored.to_lowercase().contains("skydiving")
                || stored.to_lowercase().contains("extreme"),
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
    async fn skips_short_leaves_and_disabled_flag_is_noop() {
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

    #[tokio::test]
    async fn skips_leaves_shorter_than_min_chars() {
        let dir = tempdir().unwrap();
        let store = NodeStore::open(dir.path().join("store.redb")).unwrap();
        let text_index = TextIndex::open(dir.path().join("idx")).unwrap();

        let table = Table::new("T".into());
        store.insert_table(&table).unwrap();
        let mut doc = Document::new("D".into(), &table.id);
        store.insert_document(&doc).unwrap();

        let mut short =
            PageNode::new_leaf(doc.id.clone(), "Tiny".into(), "short".into(), "s".into(), 1);
        let mut root = PageNode::new(doc.id.clone(), "Root".into(), Some("R".into()), 0);
        root.children_ids = vec![short.id.clone()];
        short.parent_id = Some(root.id.clone());
        doc.root_node_id = root.id.clone();
        store.update_document(&doc).unwrap();
        store.insert_nodes(&[root, short.clone()]).unwrap();
        text_index
            .index_node(
                &doc.id,
                &short.id,
                &table.id,
                &short.title,
                &leaf_index_text(&short),
                &[],
            )
            .unwrap();
        text_index.commit().unwrap();

        let mut questions = HashMap::new();
        questions.insert(short.id.clone(), vec!["anything?".into()]);
        let reasoner = GapMockReasoner {
            questions,
            aliases: HashMap::new(),
        };
        let cfg = ReasonRetrievalConfig {
            gap_aliases: true,
            gap_min_section_chars: 50,
            ..Default::default()
        };
        let stats = mine_gap_aliases(
            &store,
            &text_index,
            &reasoner,
            &doc.id,
            &table.id,
            &[],
            &cfg,
        )
        .await
        .unwrap();
        assert_eq!(stats.nodes_probed, 0);
        assert_eq!(stats.nodes_skipped_short, 1);
        assert_eq!(stats.questions_generated, 0);
    }
}
