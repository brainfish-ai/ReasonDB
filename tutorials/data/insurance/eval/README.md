# Insurance REASON eval

Eval suite for retrieval + answer quality over the AIA insurance tutorial corpus.

## Files

- `insurance_reason_eval.json` — cases (queries, terms, gold section labels, judge rubrics)
- Corpus docs and slugs: see `../manifest.json`

Allowed `doc_slug` values (only these four):

- `income-care-plus-2011`
- `priority-protection-pds-2025`
- `priority-protection-ibr-2025`
- `priority-protection-enhancement-2025`

## Case schema

Each entry in `cases` looks like:

| Field | Meaning |
| --- | --- |
| `id` | Stable case id (`legacy-NN`, `para-NN`, `abstain-NN`, domain ids) |
| `category` | `simple`, `specific`, `multi-condition`, `comparative`, `multi-hop`, `synthesis`, `paraphrase`, `abstain`, … |
| `query` | Natural-language question |
| `min_results` | Minimum retrieval hits expected for a pass (0 for abstain) |
| `terms` | Lowercase substrings for term-recall scoring (stem-friendly fragments OK) |
| `legacy` | `true` for the original Rust harness suite |
| `expect_abstain` | `true` when the topic is outside this corpus |
| `gold_sources` | Human labels pointing at where an answer lives |
| `judge_rubric` | Optional short rubric for an LLM judge |

### `gold_sources`

```json
{
  "doc_slug": "priority-protection-pds-2025",
  "section_path": ["Income Protection", "Waiting Period"],
  "note": "optional free text"
}
```

`section_path` values are **stable human section labels** derived from document headings (TOC / section titles). They are **not** ReasonDB node UUIDs and may not match chunk boundaries exactly. Use them as reviewable gold hints for retrieval/judging, not as hard graph IDs.

Abstain cases intentionally have empty `gold_sources`.

## Legacy subset

The first **12** cases (`legacy-01` … `legacy-12`) are an exact mirror of `TESTS` in:

`crates/reasondb-bench/src/bin/reasondb_bench_insurance.rs`

Same `query`, `terms`, `min_results`, and category mapping as the Rust harness. Keep them first and `legacy: true` so harness and JSON eval stay aligned.

Notable vocabulary-mismatch legacy case:

- `legacy-05` — “hazardous occupation or extreme sport” vs corpus wording such as “occupation, sport or pastime” / occupation guidelines (`terms`: `dangerous`, `activit`, `exclusion`).

## Composition (approximate)

| Slice | Intent |
| --- | --- |
| Legacy (12) | Regression parity with `reasondb_bench_insurance` |
| Paraphrase | User wording ≠ policy wording |
| Abstain | Topics clearly absent from these AIA life-risk docs |
| Remaining | Waiting periods, TPD, IP, Crisis Recovery, premiums, business expenses, exclusions, 2025 enhancements, IBR definitions, etc. |
