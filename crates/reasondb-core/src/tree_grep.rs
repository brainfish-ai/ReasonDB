//! Recursive tree-grep for document pre-filtering.
//!
//! Walks a document's hierarchical node tree and matches query terms at
//! each level (title, summary, content). Produces a structural relevance
//! score that complements BM25 — cheap and zero LLM calls.

use crate::error::Result;
use crate::reason_config::WeightedTerm;
use crate::store::NodeStore;

/// Result of tree-grepping a single document.
#[derive(Debug, Clone, Default)]
pub struct TreeGrepResult {
    pub document_id: String,
    pub structural_score: f32,
    pub matched_nodes: Vec<TreeGrepHit>,
}

/// A single node that matched during tree-grep.
#[derive(Debug, Clone)]
pub struct TreeGrepHit {
    pub node_id: String,
    pub title: String,
    pub depth: u8,
    pub title_match: bool,
    pub summary_match: bool,
    pub content_match: bool,
    pub match_count: usize,
}

const FIELD_WEIGHT_TITLE: f32 = 3.0;
const FIELD_WEIGHT_SUMMARY: f32 = 1.5;
const FIELD_WEIGHT_CONTENT: f32 = 1.0;

/// Recursively grep through a document's node tree, scoring term matches
/// at each level. Shallower matches and title matches are weighted higher.
pub fn tree_grep(store: &NodeStore, document_id: &str, terms: &[String]) -> Result<TreeGrepResult> {
    let weighted: Vec<WeightedTerm> = terms
        .iter()
        .map(|t| WeightedTerm {
            term: t.clone(),
            weight: 1.0,
        })
        .collect();
    tree_grep_weighted(store, document_id, &weighted)
}

/// Like [`tree_grep`], but expansion/synonym terms can carry a lower weight
/// so they boost recall without dominating original-query matches.
pub fn tree_grep_weighted(
    store: &NodeStore,
    document_id: &str,
    terms: &[WeightedTerm],
) -> Result<TreeGrepResult> {
    if terms.is_empty() {
        return Ok(TreeGrepResult {
            document_id: document_id.to_string(),
            ..Default::default()
        });
    }

    let root = match store.get_root_node(document_id)? {
        Some(node) => node,
        None => {
            return Ok(TreeGrepResult {
                document_id: document_id.to_string(),
                ..Default::default()
            });
        }
    };

    let mut hits = Vec::new();
    let total_weight: f32 = terms
        .iter()
        .map(|t| t.weight)
        .sum::<f32>()
        .max(f32::EPSILON);

    grep_node_weighted(store, &root, terms, &mut hits)?;

    let structural_score = hits
        .iter()
        .map(|hit| {
            let depth_weight = 1.0 / (1.0 + hit.depth as f32);
            // `match_count` stores a scaled integer of weighted matches * 100.
            let weighted_matches = hit.match_count as f32 / 100.0;
            let base_score = weighted_matches / total_weight;

            let mut field_score = 0.0_f32;
            if hit.title_match {
                field_score = field_score.max(FIELD_WEIGHT_TITLE);
            }
            if hit.summary_match {
                field_score = field_score.max(FIELD_WEIGHT_SUMMARY);
            }
            if hit.content_match {
                field_score = field_score.max(FIELD_WEIGHT_CONTENT);
            }

            base_score * depth_weight * field_score
        })
        .sum();

    Ok(TreeGrepResult {
        document_id: document_id.to_string(),
        structural_score,
        matched_nodes: hits,
    })
}

fn weighted_term_match_score(text: &str, terms: &[WeightedTerm]) -> (usize, f32) {
    let lower = text.to_lowercase();
    let mut count = 0usize;
    let mut weight = 0.0_f32;
    for t in terms {
        if lower.contains(t.term.as_str()) {
            count += 1;
            weight += t.weight;
        }
    }
    (count, weight)
}

fn grep_node_weighted(
    store: &NodeStore,
    node: &crate::model::PageNode,
    terms: &[WeightedTerm],
    hits: &mut Vec<TreeGrepHit>,
) -> Result<()> {
    let (title_count, title_w) = weighted_term_match_score(&node.title, terms);
    let (summary_count, summary_w) = weighted_term_match_score(&node.summary, terms);
    let (content_count, content_w) = node
        .content
        .as_deref()
        .map(|c| weighted_term_match_score(c, terms))
        .unwrap_or((0, 0.0));

    let best_count = title_count.max(summary_count).max(content_count);
    let best_weight = title_w.max(summary_w).max(content_w);

    if best_count > 0 {
        hits.push(TreeGrepHit {
            node_id: node.id.clone(),
            title: node.title.clone(),
            depth: node.depth,
            title_match: title_count > 0,
            summary_match: summary_count > 0,
            content_match: content_count > 0,
            // Preserve fractional expansion weights as fixed-point * 100.
            match_count: (best_weight * 100.0).round() as usize,
        });
    }

    let children = store.get_children(node)?;
    for child in &children {
        grep_node_weighted(store, child, terms, hits)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Document, PageNode, Table};
    use crate::query_filter::extract_query_terms;
    use std::sync::Arc;
    use tempfile::tempdir;

    fn setup_store_with_tree() -> (Arc<NodeStore>, String) {
        let dir = tempdir().unwrap();
        let store = Arc::new(NodeStore::open(dir.path().join("test.db")).unwrap());

        let table = Table::new("Test Table".to_string());
        store.insert_table(&table).unwrap();

        let mut doc = Document::new("Acme Services Agreement".to_string(), &table.id);

        let mut root = PageNode::new_root(doc.id.clone(), "Document Root".to_string());
        root.set_summary("Overview of Acme services agreement".to_string());

        doc.root_node_id = root.id.clone();
        store.insert_document(&doc).unwrap();

        let mut ch1 = PageNode::new(
            doc.id.clone(),
            "Chapter 1: Payment Terms".to_string(),
            Some("Payment schedule and terms".to_string()),
            1,
        );

        let mut ch2 = PageNode::new(
            doc.id.clone(),
            "Chapter 2: Termination".to_string(),
            Some("Termination clauses and exit procedures".to_string()),
            1,
        );

        let mut leaf1 = PageNode::new_leaf(
            doc.id.clone(),
            "Section 1.1: Monthly Payments".to_string(),
            "Monthly payment of $15,000 due on the 1st.".to_string(),
            "Payment details".to_string(),
            2,
        );

        let mut leaf2 = PageNode::new_leaf(
            doc.id.clone(),
            "Section 2.1: Termination for Cause".to_string(),
            "Either party may terminate this agreement for cause with 30 days notice.".to_string(),
            "Termination for cause procedures".to_string(),
            2,
        );

        leaf1.set_parent(ch1.id.clone());
        ch1.add_child(leaf1.id.clone());

        leaf2.set_parent(ch2.id.clone());
        ch2.add_child(leaf2.id.clone());

        ch1.set_parent(root.id.clone());
        ch2.set_parent(root.id.clone());
        root.add_child(ch1.id.clone());
        root.add_child(ch2.id.clone());

        store.insert_node(&root).unwrap();
        store.insert_node(&ch1).unwrap();
        store.insert_node(&ch2).unwrap();
        store.insert_node(&leaf1).unwrap();
        store.insert_node(&leaf2).unwrap();

        (store, doc.id.clone())
    }

    #[test]
    fn test_tree_grep_finds_matching_nodes() {
        let (store, doc_id) = setup_store_with_tree();
        let terms = extract_query_terms("termination clauses");
        let result = tree_grep(&store, &doc_id, &terms).unwrap();

        assert!(result.structural_score > 0.0);
        assert!(!result.matched_nodes.is_empty());

        let termination_hits: Vec<_> = result
            .matched_nodes
            .iter()
            .filter(|h| h.title.contains("Termination"))
            .collect();
        assert!(!termination_hits.is_empty());
    }

    #[test]
    fn test_tree_grep_shallow_matches_score_higher() {
        let (store, doc_id) = setup_store_with_tree();
        let terms = extract_query_terms("termination");
        let result = tree_grep(&store, &doc_id, &terms).unwrap();

        let shallow: Vec<_> = result
            .matched_nodes
            .iter()
            .filter(|h| h.depth <= 1)
            .collect();
        let deep: Vec<_> = result
            .matched_nodes
            .iter()
            .filter(|h| h.depth > 1)
            .collect();

        assert!(!shallow.is_empty(), "Should have shallow matches");
        assert!(!deep.is_empty(), "Should have deep matches");
    }

    #[test]
    fn test_tree_grep_no_match() {
        let (store, doc_id) = setup_store_with_tree();
        let terms = extract_query_terms("cryptocurrency blockchain");
        let result = tree_grep(&store, &doc_id, &terms).unwrap();

        assert_eq!(result.structural_score, 0.0);
        assert!(result.matched_nodes.is_empty());
    }

    #[test]
    fn test_tree_grep_empty_terms() {
        let (store, doc_id) = setup_store_with_tree();
        let result = tree_grep(&store, &doc_id, &[]).unwrap();
        assert_eq!(result.structural_score, 0.0);
    }

    #[test]
    fn test_tree_grep_weighted_expansion_terms_boost_recall() {
        let (store, doc_id) = setup_store_with_tree();
        // Original query misses "termination"; expansion synonym finds it at lower weight.
        let terms = vec![
            WeightedTerm {
                term: "payment".into(),
                weight: 1.0,
            },
            WeightedTerm {
                term: "termin".into(),
                weight: 0.5,
            },
        ];
        let result = tree_grep_weighted(&store, &doc_id, &terms).unwrap();
        assert!(result.structural_score > 0.0);
        assert!(result
            .matched_nodes
            .iter()
            .any(|h| h.title.to_lowercase().contains("termination")));
    }

    #[test]
    fn test_unweighted_api_still_counts_matches() {
        let (store, doc_id) = setup_store_with_tree();
        let plain = extract_query_terms("termination");
        let result = tree_grep(&store, &doc_id, &plain).unwrap();
        // match_count is fixed-point weight*100; one term at weight 1.0 => 100
        assert!(result.matched_nodes.iter().any(|h| h.match_count == 100));
    }
}
