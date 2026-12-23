//! Runtime configuration for REASON retrieval expansion and sufficiency checks.
//!
//! All knobs are environment variables (same pattern as `REASONDB_RERANK_*`).
//! Defaults keep the cheap path cheap: expand only on weak evidence, with
//! sufficiency check/retry opt-in pending threshold recalibration.

use crate::query_filter::{count_term_matches, extract_query_terms};

/// Configuration for query expansion and evidence sufficiency.
#[derive(Debug, Clone, PartialEq)]
pub struct ReasonRetrievalConfig {
    /// When false, never call LLM query expansion / decomposition.
    pub query_expand: bool,
    /// Expand when the top BM25 score is strictly below this value.
    pub expand_min_top_bm25: f32,
    /// Expand when query-term coverage in top candidates is strictly below this
    /// fraction in `[0, 1]`.
    pub expand_min_term_coverage: f32,
    /// How many top BM25 candidates to inspect for term coverage.
    pub expand_coverage_top_k: usize,
    /// Relative weight for expansion terms in tree-grep (original terms = 1.0).
    pub expand_term_weight: f32,
    /// Relative weight applied when merging BM25 scores from expansion queries.
    pub expand_bm25_weight: f32,
    /// When true, check verifier sufficiency after Phase 4 and optionally retry.
    pub sufficiency_check: bool,
    /// Confidence at/above which evidence is treated as clearly sufficient
    /// without needing an extra LLM call (reuses verifier score).
    pub sufficiency_clear_confidence: f32,
    /// When true, run one expanded-query retry if first-pass evidence is weak.
    pub sufficiency_retry: bool,
    /// When true, ingest summaries request alternative phrasings (`aliases`).
    pub ingest_aliases: bool,
    /// When true, after ingest run gap-driven alias mining on leaf sections.
    /// Opt-in: generates synthetic lay questions, probes BM25 retrieval, and
    /// only indexes filtered aliases for true vocabulary gaps.
    pub gap_aliases: bool,
    /// How many synthetic end-user questions to generate per leaf/section.
    pub gap_questions_per_node: usize,
    /// Legacy name kept for env compatibility; prefer `gap_bm25_pool` for the
    /// miss bar. Still used as a floor when computing the BM25 probe pool.
    pub gap_top_k: usize,
    /// BM25 candidate pool: a section is a vocabulary gap only when it is
    /// absent from this many top BM25 hits (not a rerank miss).
    pub gap_bm25_pool: usize,
    /// Max new gap aliases stored per leaf after filtering.
    pub gap_max_aliases_per_node: usize,
    /// Skip leaves whose body is shorter than this many chars (boilerplate).
    pub gap_min_section_chars: usize,
    /// Reject alias terms whose leaf document-frequency exceeds this fraction
    /// of leaves in the same document (generic / high-DF pollution).
    pub gap_max_df_fraction: f32,
}

impl Default for ReasonRetrievalConfig {
    fn default() -> Self {
        Self {
            query_expand: true,
            // Tantivy BM25 on short NL queries often scores common OR-hits in the
            // low single digits; below this we treat coverage as weak.
            expand_min_top_bm25: 4.0,
            expand_min_term_coverage: 0.45,
            expand_coverage_top_k: 5,
            expand_term_weight: 0.5,
            expand_bm25_weight: 0.75,
            // Opt-in: PR #58 A/B showed over-abstention (54/68 alone, 20 abstentions).
            sufficiency_check: false,
            sufficiency_clear_confidence: 0.8,
            sufficiency_retry: false,
            ingest_aliases: true,
            // Opt-in: gap mining adds LLM calls after summarization.
            gap_aliases: false,
            // Fewer probes + stricter miss/filter defaults keep ingest cost down
            // and avoid the Dec-14 alias-bloat regressions.
            gap_questions_per_node: 2,
            gap_top_k: 5,
            gap_bm25_pool: 20,
            gap_max_aliases_per_node: 3,
            gap_min_section_chars: 120,
            gap_max_df_fraction: 0.12,
        }
    }
}

impl ReasonRetrievalConfig {
    /// Load from environment variables, falling back to defaults.
    pub fn from_env() -> Self {
        let defaults = Self::default();
        Self {
            query_expand: env_bool("REASONDB_QUERY_EXPAND", defaults.query_expand),
            expand_min_top_bm25: env_f32(
                "REASONDB_EXPAND_MIN_TOP_BM25",
                defaults.expand_min_top_bm25,
            ),
            expand_min_term_coverage: env_f32(
                "REASONDB_EXPAND_MIN_TERM_COVERAGE",
                defaults.expand_min_term_coverage,
            )
            .clamp(0.0, 1.0),
            expand_coverage_top_k: env_usize(
                "REASONDB_EXPAND_COVERAGE_TOP_K",
                defaults.expand_coverage_top_k,
            )
            .max(1),
            expand_term_weight: env_f32("REASONDB_EXPAND_TERM_WEIGHT", defaults.expand_term_weight)
                .clamp(0.0, 1.0),
            expand_bm25_weight: env_f32("REASONDB_EXPAND_BM25_WEIGHT", defaults.expand_bm25_weight)
                .clamp(0.0, 1.0),
            sufficiency_check: env_bool("REASONDB_SUFFICIENCY_CHECK", defaults.sufficiency_check),
            sufficiency_clear_confidence: env_f32(
                "REASONDB_SUFFICIENCY_CLEAR_CONFIDENCE",
                defaults.sufficiency_clear_confidence,
            )
            .clamp(0.0, 1.0),
            sufficiency_retry: env_bool("REASONDB_SUFFICIENCY_RETRY", defaults.sufficiency_retry),
            ingest_aliases: env_bool("REASONDB_INGEST_ALIASES", defaults.ingest_aliases),
            gap_aliases: env_bool("REASONDB_GAP_ALIASES", defaults.gap_aliases),
            gap_questions_per_node: env_usize(
                "REASONDB_GAP_QUESTIONS_PER_NODE",
                defaults.gap_questions_per_node,
            )
            .max(1),
            gap_top_k: env_usize("REASONDB_GAP_TOP_K", defaults.gap_top_k).max(1),
            gap_bm25_pool: env_usize("REASONDB_GAP_BM25_POOL", defaults.gap_bm25_pool).max(1),
            gap_max_aliases_per_node: env_usize(
                "REASONDB_GAP_MAX_ALIASES_PER_NODE",
                defaults.gap_max_aliases_per_node,
            )
            .max(1),
            gap_min_section_chars: env_usize(
                "REASONDB_GAP_MIN_SECTION_CHARS",
                defaults.gap_min_section_chars,
            ),
            gap_max_df_fraction: env_f32(
                "REASONDB_GAP_MAX_DF_FRACTION",
                defaults.gap_max_df_fraction,
            )
            .clamp(0.0, 1.0),
        }
    }
}

fn env_bool(key: &str, default: bool) -> bool {
    std::env::var(key)
        .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(default)
}

fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(default)
}

/// A search term with a relative weight for structural scoring.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightedTerm {
    pub term: String,
    pub weight: f32,
}

/// Build weighted terms: original query terms at weight 1.0, expansion terms at
/// `expand_weight` (deduped; original wins on collision).
pub fn merge_weighted_terms(
    original_query: &str,
    expansion_texts: &[String],
    expand_weight: f32,
) -> Vec<WeightedTerm> {
    let mut out: Vec<WeightedTerm> = extract_query_terms(original_query)
        .into_iter()
        .map(|term| WeightedTerm { term, weight: 1.0 })
        .collect();

    let mut seen: std::collections::HashSet<String> = out.iter().map(|t| t.term.clone()).collect();

    for text in expansion_texts {
        for term in extract_query_terms(text) {
            if seen.insert(term.clone()) {
                out.push(WeightedTerm {
                    term,
                    weight: expand_weight,
                });
            }
        }
    }

    out.sort_by(|a, b| {
        b.term
            .len()
            .cmp(&a.term.len())
            .then_with(|| a.term.cmp(&b.term))
    });
    out
}

/// Fraction of original query terms that appear in the concatenated candidate text.
pub fn query_term_coverage(query: &str, candidate_text: &str) -> f32 {
    let terms = extract_query_terms(query);
    if terms.is_empty() {
        return 1.0;
    }
    let matched = count_term_matches(candidate_text, &terms);
    matched as f32 / terms.len() as f32
}

/// Decide whether BM25 evidence is too weak to skip LLM expansion.
///
/// Unlike the old hit-count threshold, this uses retrieval *quality* signals:
/// a low top BM25 score and/or poor query-term coverage in the top hits.
pub fn evidence_is_weak(
    top_bm25_score: f32,
    term_coverage: f32,
    config: &ReasonRetrievalConfig,
) -> bool {
    top_bm25_score < config.expand_min_top_bm25 || term_coverage < config.expand_min_term_coverage
}

/// Whether verifier confidence alone is clearly sufficient (no extra LLM call).
pub fn clearly_sufficient(
    confidence: f32,
    is_sufficient: Option<bool>,
    config: &ReasonRetrievalConfig,
) -> bool {
    if let Some(true) = is_sufficient {
        return true;
    }
    if let Some(false) = is_sufficient {
        return false;
    }
    confidence >= config.sufficiency_clear_confidence
}

/// Metadata key used to store ingest aliases on `NodeMetadata.attributes`.
pub const ALIASES_ATTR_KEY: &str = "aliases";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_when_low_score_even_with_many_hits() {
        let cfg = ReasonRetrievalConfig::default();
        // Case #5 pathology: many OR-hits but weak top score / coverage.
        assert!(evidence_is_weak(1.2, 0.2, &cfg));
    }

    #[test]
    fn strong_when_high_score_and_coverage() {
        let cfg = ReasonRetrievalConfig::default();
        assert!(!evidence_is_weak(8.0, 0.8, &cfg));
    }

    #[test]
    fn expand_on_low_coverage_despite_high_score() {
        let cfg = ReasonRetrievalConfig::default();
        assert!(evidence_is_weak(9.0, 0.1, &cfg));
    }

    #[test]
    fn weighted_terms_prefer_original_weight() {
        let terms = merge_weighted_terms(
            "hazardous occupation extreme sport",
            &["dangerous activity exclusion occupation".into()],
            0.5,
        );
        let occ = terms.iter().find(|t| t.term == "occup").unwrap();
        assert_eq!(occ.weight, 1.0);
        let dang = terms.iter().find(|t| t.term.starts_with("danger"));
        assert!(dang.is_some());
        assert!((dang.unwrap().weight - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn term_coverage_counts_distinct_query_stems() {
        let coverage = query_term_coverage(
            "waiting period income protection",
            "The Waiting Period for Income Protection begins on the date...",
        );
        assert!(coverage >= 0.66);
    }

    #[test]
    fn clearly_sufficient_uses_flag_or_threshold() {
        let cfg = ReasonRetrievalConfig::default();
        assert!(clearly_sufficient(0.5, Some(true), &cfg));
        assert!(!clearly_sufficient(0.95, Some(false), &cfg));
        assert!(clearly_sufficient(0.85, None, &cfg));
        assert!(!clearly_sufficient(0.5, None, &cfg));
    }

    #[test]
    fn defaults_keep_sufficiency_opt_in() {
        let cfg = ReasonRetrievalConfig::default();
        assert!(cfg.query_expand);
        assert!(cfg.ingest_aliases);
        assert!(!cfg.sufficiency_check);
        assert!(!cfg.sufficiency_retry);
        assert!(!cfg.gap_aliases);
        assert_eq!(cfg.gap_questions_per_node, 2);
        assert_eq!(cfg.gap_top_k, 5);
        assert_eq!(cfg.gap_bm25_pool, 20);
        assert_eq!(cfg.gap_max_aliases_per_node, 3);
        assert_eq!(cfg.gap_min_section_chars, 120);
        assert!((cfg.gap_max_df_fraction - 0.12).abs() < f32::EPSILON);
    }
}
