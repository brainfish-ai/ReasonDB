<br>

<p align="center">
    <img src="./assets/logo.svg" alt="ReasonDB" width="140" />
</p>

<h3 align="center">
    <strong>AI-Native Document Intelligence</strong>
</h3>

<p align="center">
    The database that understands your documents.<br/>
    Built for AI agents that need to reason, not just retrieve.
</p>

<br>

<p align="center">
    <a href="https://github.com/reasondb/reasondb/releases"><img src="https://img.shields.io/github/v/release/reasondb/reasondb?color=6C5CE7&include_prereleases&label=version&sort=semver&style=flat-square" alt="Version"></a>
    &nbsp;
    <a href="https://github.com/reasondb/reasondb"><img src="https://img.shields.io/badge/built_with-Rust-dca282.svg?style=flat-square" alt="Built with Rust"></a>
    &nbsp;
    <a href="https://github.com/reasondb/reasondb/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/reasondb/reasondb/ci.yml?style=flat-square&branch=main&label=CI" alt="CI"></a>
    &nbsp;
    <a href="https://github.com/reasondb/reasondb/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-ReasonDB_v1.0-00bfff.svg?style=flat-square" alt="License"></a>
</p>

<p align="center">
    <a href="https://hub.docker.com/r/brainfishai/reasondb"><img src="https://img.shields.io/docker/pulls/brainfishai/reasondb?label=docker%20pulls&style=flat-square" alt="Docker Pulls"></a>
    &nbsp;
    <a href="https://github.com/reasondb/reasondb"><img src="https://img.shields.io/github/stars/reasondb/reasondb?color=FFD700&style=flat-square&label=stars" alt="GitHub Stars"></a>
    &nbsp;
    <a href="https://github.com/reasondb/reasondb"><img src="https://img.shields.io/github/downloads/reasondb/reasondb/total?color=8259dd&label=downloads&style=flat-square" alt="Downloads"></a>
</p>

<p align="center">
    <a href="https://reason-db.devdoc.sh">Docs</a>
    &nbsp;&bull;&nbsp;
    <a href="https://reason-db.devdoc.sh/documentation/page/quickstart">Quick Start</a>
    &nbsp;&bull;&nbsp;
    <a href="https://reason-db.devdoc.sh/api-reference/introduction">API Reference</a>
</p>

<br>

<p align="center">
    <strong>Similarity is not relevance.</strong> ReasonDB replaces vector-similarity RAG with hierarchical reasoning retrieval:<br/>
    documents become trees, and questions walk the branches.
</p>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="./assets/reasondb-architecture-dark.gif">
        <source media="(prefers-color-scheme: light)" srcset="./assets/reasondb-architecture-light.gif">
        <img src="./assets/reasondb-architecture-dark.png" width="100%" alt="How ReasonDB works. Add documents once: ReasonDB builds a tree of sections with LLM summaries and stores the tree plus a keyword index. For every question: a keyword search finds likely sections, a decision model chooses which branches to explore, and an LLM reads the best sections and returns the answer with the path it took and a confidence score.">
    </picture>
</p>

<br>

<img src="./assets/ReasonDB_Client_Demo.gif" alt="ReasonDB Client Demo" width="100%">

<br>

<h2>What is ReasonDB?</h2>

ReasonDB is an AI-native document database built in Rust, designed to go beyond simple retrieval. While traditional databases and vector stores treat documents as data to be indexed, ReasonDB treats them as **knowledge to be understood** - preserving document structure, enabling LLM-guided traversal, and extracting precise answers with full context.

ReasonDB introduces **Hierarchical Reasoning Retrieval (HRR)**, a fundamentally new architecture where the LLM doesn't just consume retrieved content - it actively navigates your document structure to find exactly what it needs, like a human expert scanning summaries, drilling into relevant sections, and synthesizing answers.

> **ReasonDB is not another vector database.** It's a reasoning engine that preserves document hierarchy, enabling AI to traverse your knowledge the way a domain expert would.

**Key features of ReasonDB include:**

- **Hierarchical Reasoning Retrieval**: LLM-guided tree traversal with parallel beam search - AI navigates document structure instead of relying on similarity matching
- **RQL Query Language**: SQL-like syntax with built-in `SEARCH` (BM25) and `REASON` (LLM) clauses in a single query
- **Plugin Architecture**: Extensible extraction pipeline - PDF, Office, images, audio, and URLs out of the box via [MarkItDown](https://github.com/microsoft/markitdown)
- **Multi-Provider LLM Support**: OpenAI, Anthropic, Gemini, Cohere, Vertex AI, AWS Bedrock, **Vercel AI Gateway**, and more — defaults to current cheap/capable models (e.g. `gpt-6-luna`); switch providers without code changes
- **Production Ready**: ACID-compliant storage, API key auth, rate limiting, token/cost usage in traces + Prometheus, async parallel traversal — all in a single Rust binary

<h2>Contents</h2>

- [What is ReasonDB?](#what-is-reasondb)
- [The Problem](#the-problem)
- [Benchmarks](#benchmarks)
- [How It Works](#how-it-works)
- [Quick Start](#quick-start)
- [One-Click Cloud Deploy](#one-click-cloud-deploy)
- [Interactive Tutorials](#interactive-tutorials)
- [Query with RQL](#query-with-rql)
- [Plugin Architecture](#plugin-architecture)
- [Use Cases](#use-cases)
- [Tech Stack](#tech-stack)
- [Documentation](#documentation)
- [Community](#community)
- [Contributing](#contributing)
- [License](#license)

<h2>The Problem</h2>

AI agents today are limited by their databases:

| Approach | What It Does | Why It Fails |
|----------|--------------|--------------|
| **Vector DBs** | Finds "similar" chunks | Loses structure. A contract's termination clause isn't "similar" to your question about exit terms - but it's the answer. |
| **RAG Pipelines** | Retrieves then generates | Garbage in, garbage out. Wrong chunks retrieved means wrong answers, no matter how capable the LLM. |
| **Knowledge Graphs** | Maps explicit relationships | Requires manual entity extraction. Can't handle the messy reality of real documents. |

**The result?** AI agents that hallucinate, miss critical context, or drown in irrelevant chunks.

ReasonDB solves this by letting the LLM **reason through** your documents - not just search them.

<h2>Benchmarks</h2>

Insurance REASON quality/cost on the Vercel AI Gateway (4 policy docs → **1,927** summarized nodes). Eval: **68** cases (`tutorials/data/insurance/eval/insurance_reason_eval.json` — 12 legacy, 14 paraphrase, 9 abstain, 33 domain). Default LLM: **`openai/gpt-6-luna`** via Gateway. Current defaults (post [PR #58](https://github.com/brainfish-ai/ReasonDB/pull/58)): weak-evidence query expansion **ON**, ingest summary aliases **ON**, sufficiency check **OFF** (opt-in), cascade **off**, local reranker **bge-reranker-v2-m3 INT8** available. Costs are Gateway **list prices**. Pass rate is the harness term-match bar (≥50% expected terms), not a human judgment. REASON benches send `nocache: true`.

### Headline: baseline vs current defaults (68 cases)

| Config | Pass | Term recall | Gold@5 | Judge | Paraphrase | Abstain | Domain | Legacy | LLM calls | Query cost | p50 / p95 | Ingest |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Baseline (PR #58 features off) | 57/68 | 79% | 63% | 38% | 8/14 | 8/9 | — | 11/12 | 434 | $0.206 | 5.2 / 8.3 s | $0.240 |
| **Current defaults** (expand + aliases; sufficiency off) | **63/68** | **86.9%** | **73.0%** | **47%** | **13/14** | 7/9 | **32/33** | 11/12 | 501 | $0.221 | 7.5 / 11.0 s | $0.262 |

Sources: [`pr58-recall-eval-2026-12-14.json`](./benches/results/pr58-recall-eval-2026-12-14.json) (baseline), [`current-defaults-2026-12-14/`](./benches/results/current-defaults-2026-12-14/) (defaults; commit `1482e20` cell A). Single run per cell — 1–2 case differences are noise; judge noise about ±6 points. Legacy case **#5** fails in all configs (expected term `dangerous` is not in the corpus; wording is “occupation, sport or pastime”).

A Decisions-provider run (`REASONDB_DECISION_PROVIDER=decisions`, model `typesafe-ai/jev-1.14.0`) is **pending re-bench** after Gateway client fixes (user-only roles, process-wide service/caches, path-cache wiring, per-request delta stats). Earlier live-bench signal on 68 cases matched the LLM control at 61/68 with judge ~50% vs ~48% and lower p50/p95 / query cost; publish updated numbers after the next matrix run.

### Reproduce

```bash
export AI_GATEWAY_API_KEY=...
JUDGE=1 ./scripts/bench_llm_gateway.sh

# Reuse a prior ingest DB across cells
SKIP_INGEST=1 INGEST_CACHE_DIR=/path/to/cache JUDGE=1 ./scripts/bench_llm_gateway.sh

# Non-LLM Criterion + HTTP suite (no API key)
./scripts/run_benchmarks.sh
```

Config knobs (including opt-in gap-driven alias mining: `REASONDB_GAP_ALIASES`, `REASONDB_GAP_QUESTIONS_PER_NODE`, `REASONDB_GAP_BM25_POOL`, `REASONDB_GAP_MAX_ALIASES_PER_NODE`, …) are documented in [`docs/guides/configuration.mdx`](./docs/guides/configuration.mdx). Sufficiency check/retry and gap alias mining are off by default. Ablations, cascade calibration, and historical 12-case numbers: [`docs/benchmarks.md`](./docs/benchmarks.md).

### Insurance Policy Analyser — Live Demo

The insurance corpus above powers this tutorial app. It runs `REASON` queries and shows the traversal trace — which nodes the LLM visited, why it selected them, and how it synthesized the answer.

<img src="./assets/Insurance_Policy_Analyser_Demo.gif" alt="Insurance Policy Analyser Demo" width="100%">

> Tutorial source: [`tutorials/06-insurance/`](./tutorials/06-insurance/)

<h2>How It Works</h2>

```mermaid
flowchart LR
    subgraph Ingest["Add documents (once)"]
        direction LR
        A["1. Add documents<br/>PDF, Office, web pages"] --> B["2. Build a tree<br/>sections + LLM summaries"]
        B --> C[("3. Store it<br/>tree + keyword index")]
    end

    subgraph Query["Ask questions (every query)"]
        direction LR
        Q1["1. Ask a question<br/>RQL via API, CLI or app"] --> Q2["2. Find likely sections<br/>keyword search (BM25)"]
        Q2 --> Q3["3. Choose branches<br/>decision model picks which to explore"]
        Q3 --> Q4["4. Read the best sections<br/>LLM extracts the answer"]
        Q4 --> R["Answer + reasoning path<br/>with confidence score"]
    end

    C -. "read by queries" .-> Q2
```

**Add documents (once)**

1. **Add documents** - Extractor plugins turn PDFs, Office files and URLs into Markdown (built-in: [MarkItDown](https://github.com/microsoft/markitdown)); pre-chunked JSON can skip this via `/ingest/chunks`
2. **Build a tree** - Content is chunked into sections and organized into a hierarchical tree; an LLM writes a summary for each node (bottom-up), keeping per-chunk metadata such as page numbers and line ranges
3. **Store it** - The tree is saved in the embedded store alongside a keyword (BM25) index

**Ask questions (every query)**

1. **Ask a question** - Send an RQL `REASON` query through the HTTP API, CLI or desktop client
2. **Find likely sections** - Keyword search picks candidate documents and sections; weak evidence triggers an LLM query expansion, and a structural filter plus summary ranking narrows the list
3. **Choose branches** - A decision model chooses which branches of the tree to explore (falling back to the LLM if needed), using parallel beam search
4. **Read the best sections** - An LLM reads the selected leaves and extracts the answer, returned with a confidence score and the full reasoning path

<h2>Quick Start</h2>

Get from zero to intelligent document search in under 5 minutes.

#### Download pre-built binaries

Grab the [latest release](https://github.com/brainfish-ai/reasondb/releases/latest) for your platform:

| Platform | Architecture | Download |
|----------|-------------|----------|
| **macOS** | Apple Silicon (M1/M2/M3/M4) | [aarch64-apple-darwin](https://github.com/brainfish-ai/reasondb/releases/latest) |
| **Linux** | x86_64 | [x86_64-unknown-linux-gnu](https://github.com/brainfish-ai/reasondb/releases/latest) |
| **Linux** | ARM64 | [aarch64-unknown-linux-gnu](https://github.com/brainfish-ai/reasondb/releases/latest) |
| **Windows** | x86_64 | [x86_64-pc-windows-msvc](https://github.com/brainfish-ai/reasondb/releases/latest) |

> **ReasonDB Client:** A desktop app is also available for [macOS (.dmg) and Windows (.msi)](https://github.com/brainfish-ai/reasondb/releases/latest).

<details>
<summary><strong>macOS: "ReasonDB.app" Not Opened</strong></summary>

<br>

Since ReasonDB is in alpha, the desktop app is not yet signed with an Apple Developer certificate. macOS Gatekeeper will block it on first launch. To open it:

1. **Right-click** (or Control-click) on `ReasonDB.app` and select **Open**
2. Click **Open** in the confirmation dialog

Or remove the quarantine attribute from the terminal:

```bash
xattr -cr /Applications/ReasonDB.app
```

You can also go to **System Settings → Privacy & Security**, scroll down, and click **Open Anyway** next to the ReasonDB message.

</details>

#### Install with Homebrew (macOS / Linux)

```bash
brew tap brainfish-ai/reasondb-tap
brew install reasondb
```

#### Install with one line (macOS / Linux)

No Homebrew? Download and install directly:

```bash
# macOS Apple Silicon
curl -L https://github.com/brainfish-ai/reasondb/releases/latest/download/reasondb-$(curl -s https://api.github.com/repos/brainfish-ai/reasondb/releases/latest | grep tag_name | cut -d'"' -f4)-aarch64-apple-darwin.tar.gz | tar -xz && sudo mv reasondb /usr/local/bin/

# Linux x86_64
curl -L https://github.com/brainfish-ai/reasondb/releases/latest/download/reasondb-$(curl -s https://api.github.com/repos/brainfish-ai/reasondb/releases/latest | grep tag_name | cut -d'"' -f4)-x86_64-unknown-linux-gnu.tar.gz | tar -xz && sudo mv reasondb /usr/local/bin/
```

#### Install from source

```bash
git clone https://github.com/brainfish-ai/ReasonDB.git && cd ReasonDB
cargo build --release
```

To also set up the desktop app and tutorials, install JS dependencies from the repo root:

```bash
yarn install          # installs apps/, packages/, and tutorials/ in one step
yarn build:packages   # builds the shared @reasondb/rql-editor package
```

#### Configure your LLM provider

```bash
reasondb config init
```

Built-in defaults (override with `REASONDB_MODEL`):

| Provider (`REASONDB_LLM_PROVIDER`) | Default model |
|---|---|
| `openai` | `gpt-6-luna` |
| `gateway` (Vercel AI Gateway) | `openai/gpt-6-luna` |
| `anthropic` | `claude-sonnet-5-5` |
| `gemini` / `vertex` | `gemini-3.5-flash-lite` |
| `bedrock` | `anthropic.claude-haiku-5-5` |
| `glm` / `kimi` / `ollama` / `cohere` | see `crates/reasondb-core/src/llm/defaults.rs` |

| Variable | Description |
|---|---|
| `REASONDB_LLM_PROVIDER` | `openai`, `anthropic`, `gemini`, `cohere`, `glm`, `kimi`, `ollama`, `vertex`, `bedrock`, or **`gateway`** |
| `REASONDB_LLM_API_KEY` | API key for most providers |
| `AI_GATEWAY_API_KEY` | Preferred key for `gateway` (then `VERCEL_TEAM_TOKEN`, then `REASONDB_LLM_API_KEY`) |
| `REASONDB_MODEL` | Optional model override (Gateway uses provider-prefixed ids, e.g. `openai/gpt-6-luna`) |
| `REASONDB_CHUNK_STRATEGY` | Ingest chunking; default **`markdown_aware`** (`agentic` is opt-in) |
| `REASONDB_DECISION_PROVIDER` | `decisions` (default) or `llm`: route traversal / sufficiency / expand-gate to a Decisions model via the AI Gateway (same `AI_GATEWAY_API_KEY`); falls back to the LLM path on errors/refusals or missing credentials |
| `REASONDB_DECISION_MODEL` | Decisions model id (default `typesafe-ai/jev-1.14.0`) |
| `REASONDB_DECISION_CONCURRENCY` | Max concurrent decision requests (default `8`) |
| `REASONDB_SPECULATIVE_EXPANSION` | Start expansion while the expand-gate is in flight (default off) |
| `REASONDB_DECISION_CACHE` / `REASONDB_PATH_CACHE` | Decision-answer cache (default on) / reasoning-path cache (default off) |

See [Configuration](docs/guides/configuration.mdx) for per-step toggles, thresholds, and cache sizing.

Example with Vercel AI Gateway:

```bash
export REASONDB_LLM_PROVIDER=gateway
export AI_GATEWAY_API_KEY=...   # https://ai-gateway.vercel.sh/v1
reasondb serve
```

#### Start the server

```bash
reasondb serve
```

Server starts at **http://localhost:4444** with Swagger UI at **http://localhost:4444/swagger-ui/**

#### Run using Docker

```bash
docker run --rm --pull always --name reasondb -p 4444:4444 \
  -e REASONDB_LLM_PROVIDER=gateway \
  -e AI_GATEWAY_API_KEY=... \
  brainfishai/reasondb:latest serve
```

Or use the Makefile for local development:

```bash
make docker-up        # Build and start
make docker-up-d      # Start in background
make docker-logs      # View logs
make docker-down      # Stop containers
make docker-down-v    # Stop and remove data volume
make docker-ps        # Check health status
```

#### Cluster Console (Web UI)

The Cluster Console is a Rust Axum app (`crates/reasondb-webui`). It talks to a running ReasonDB server over HTTP (default **http://127.0.0.1:5173**).

```bash
# Terminal 1 — server
reasondb serve --host 127.0.0.1 --port 4444

# Terminal 2 — Cluster Console
make client-dev
# or: cargo run -p reasondb-webui
# Env: REASONDB_URL, REASONDB_UI_HOST, REASONDB_UI_PORT, REASONDB_API_KEY
```

The published Docker image includes both `reasondb-server` and `reasondb-webui`. Cloud templates run them as two containers from `brainfishai/reasondb:latest`.

#### One-Click Cloud Deploy

Launch ReasonDB in your own cloud account. Templates live under `deploy/`.

| Cloud | What you get | Deploy |
|-------|--------------|--------|
| **AWS** | EC2 + EBS (standalone or 3-node cluster) + Cluster Console | [![Launch Stack](https://cdn.rawgit.com/buildkite/cloudformation-launch-stack-button-svg/master/launch-stack.svg)](https://console.aws.amazon.com/cloudformation/home#/stacks/create/review?stackName=reasondb&templateURL=https://raw.githubusercontent.com/brainfish-ai/ReasonDB/main/deploy/aws/cloudformation/reasondb.yaml) |
| **GCP** | Cloud Run API (single port; ephemeral storage) | [![Run on Google Cloud](https://deploy.cloud.run/button.svg)](https://deploy.cloud.run/?git_repo=https://github.com/brainfish-ai/ReasonDB&dir=deploy/gcp/cloud-run) |
| **Azure** | Container Instances (API + Console) + Azure Files | [![Deploy to Azure](https://aka.ms/deploytoazurebutton)](https://portal.azure.com/#create/Microsoft.Template/uri/https%3A%2F%2Fraw.githubusercontent.com%2Fbrainfish-ai%2FReasonDB%2Fmain%2Fdeploy%2Fazure%2Fazuredeploy.json) |

- AWS template: `deploy/aws/cloudformation/reasondb.yaml`
- GCP Cloud Run: `deploy/gcp/cloud-run/` — [deploy button URL](https://deploy.cloud.run/?git_repo=https://github.com/brainfish-ai/ReasonDB&dir=deploy/gcp/cloud-run)
- Azure ARM: `deploy/azure/azuredeploy.json` — [portal deploy URL](https://portal.azure.com/#create/Microsoft.Template/uri/https%3A%2F%2Fraw.githubusercontent.com%2Fbrainfish-ai%2FReasonDB%2Fmain%2Fdeploy%2Fazure%2Fazuredeploy.json)

For Terraform/Pulumi VM deploys, see [docs/guides/deployment](docs/guides/deployment/overview.mdx).

#### ReasonDB Desktop App (optional Tauri)

Packaged desktop releases still use the Tauri + React app under `apps/reasondb-client`. The repo Yarn workspace covers that app plus tutorials.

```bash
yarn install
yarn build:packages
make client-app          # Tauri desktop (dev)
make client-app-build    # production desktop build
```

#### Interactive Tutorials

Six hands-on tutorial apps are included, each running a Next.js app against a live ReasonDB server:

| Tutorial | Workspace name | Port |
|----------|---------------|------|
| 01 — RQL Basics | `tutorial-rql-basics` | 5000 |
| 02 — Legal Search | `tutorial-legal-search` | 5001 |
| 03 — Research Papers | `tutorial-research-papers` | 5002 |
| 04 — Knowledge Base | `tutorial-knowledge-base` | 5003 |
| 05 — PDF Financials | `tutorial-pdf-financials` | 5004 |
| 06 — Insurance Analyser | `tutorial-insurance-demo` | 5005 |

```bash
# Start any tutorial by its workspace name
yarn workspace tutorial-rql-basics dev
yarn workspace tutorial-insurance-demo dev

# Fetch sample data for all tutorials
yarn tutorials:fetch-all
```

> All tutorials require a running ReasonDB server — start one with `reasondb serve` before launching a tutorial.

<h2>Query with RQL</h2>

ReasonDB uses **RQL** - a SQL-like query language with built-in `SEARCH` and `REASON` clauses.

Here's ReasonDB answering a question **about itself** — the README ingested as a document:

```sql
SELECT * FROM docs REASON 'What is ReasonDB?';
```

```json
{
  "documents": [
    {
      "title": "ReasonDB README",
      "score": 0.97,
      "matched_nodes": [
        {
          "title": "What is ReasonDB?",
          "content": "ReasonDB is an AI-native document database built in Rust, designed to go beyond simple retrieval. It treats documents as knowledge to be understood — preserving document structure, enabling LLM-guided traversal, and extracting precise answers with full context.",
          "path": ["ReasonDB README", "What is ReasonDB?"],
          "confidence": 0.97,
          "reasoning_trace": [
            {
              "node_title": "ReasonDB README",
              "decision": "Introduction section directly addresses the query",
              "confidence": 0.91
            },
            {
              "node_title": "What is ReasonDB?",
              "decision": "Node title matches query exactly — drilling into content",
              "confidence": 0.97
            }
          ]
        }
      ]
    }
  ],
  "total_count": 1,
  "execution_time_ms": 4213
}
```

Every answer includes the **matched node content**, the **path** through the document tree the LLM traversed, a **reasoning trace** explaining each navigation decision, and a **confidence score**. No black-box retrieval — full transparency.

```sql
-- Fast keyword search (BM25, ~50ms)
SELECT * FROM contracts SEARCH 'payment terms' LIMIT 5;

-- LLM-guided reasoning (navigates the document tree)
SELECT * FROM contracts REASON 'What are the late fees and penalties?';

-- Combine filters, search, and reasoning in one query
SELECT * FROM contracts
WHERE tags CONTAINS ANY ('nda') AND metadata.value_usd > 10000
SEARCH 'termination clause'
REASON 'What are the exit conditions?'
LIMIT 5;
```

<details>
<summary><strong>Compare: Vector DB vs ReasonDB</strong></summary>

<br>

**Vector DB Approach**
```
Query: "What are the termination conditions?"

→ Embed query as vector
→ Find 5 "similar" chunks
→ Hope one contains the answer

Result: Random paragraphs mentioning "termination"
        scattered across the document. No context.
        LLM hallucinates missing details.
```

**ReasonDB Approach**
```
Query: "What are the termination conditions?"

→ LLM reads document summary
→ Identifies "Section 8: Termination" as relevant
→ Navigates to section, reads subsection summaries
→ Drills into "8.2 Conditions for Termination"
→ Extracts complete answer with full context

Result: Precise answer citing specific clauses,
        with confidence score and reasoning path.
```

</details>

<h2>Plugin Architecture</h2>

ReasonDB uses a **plugin system** for document extraction. Plugins are external processes (Python, Node.js, Bash, or compiled binaries) that communicate via JSON over stdin/stdout.

| What ships out of the box | What you can add |
|---------------------------|------------------|
| **markitdown** - PDF, Word, Excel, PowerPoint, HTML, images (OCR), audio, YouTube, and more | Custom extractors, post-processors, chunkers, summarizers |

```bash
# List installed plugins
curl http://localhost:4444/v1/plugins

# Test a plugin
curl -X POST http://localhost:4444/v1/plugins/markitdown/test \
  -H "Content-Type: application/json" \
  -d '{"operation":"extract","params":{"source_type":"file","path":"/tmp/doc.pdf"}}'
```

Community plugins can be installed by dropping a directory into `$REASONDB_PLUGINS_DIR` (default: `./plugins`). See the [Plugin Guide](https://reason-db.devdoc.sh/documentation/page/guides/plugins) for details.

<h2>Use Cases</h2>

- **Legal Document Analysis** - Navigate complex contracts, find specific clauses, compare terms across agreements
- **Research & Knowledge Management** - Build searchable knowledge bases from papers, reports, and documentation
- **Customer Support Intelligence** - Transform support docs into an AI agent that finds precise answers
- **Compliance & Policy** - Query policy documents in natural language with full section references
- **AI Agent Data Layer** - Give your agents structured access to unstructured knowledge with reasoning capabilities

<h2>Tech Stack</h2>

| Component | Technology | Purpose |
|-----------|-----------|---------|
| **Storage** | [redb](https://github.com/cberner/redb) | Pure Rust, ACID-compliant embedded database |
| **Search** | [tantivy](https://github.com/quickwit-oss/tantivy) | Blazing fast BM25 full-text search |
| **Extraction** | Plugin System | Process-based plugins (Python, Node.js, Bash, binaries) |
| **Runtime** | [tokio](https://tokio.rs) | Async parallel branch exploration |
| **HTTP** | [axum](https://github.com/tokio-rs/axum) | Fast, ergonomic web framework |
| **LLM** | [rig-core](https://github.com/0xPlaygrounds/rig) | Multi-provider LLM abstraction |
| **API Docs** | [utoipa](https://github.com/juhaku/utoipa) | OpenAPI 3.0 + Swagger UI |
| **Container** | Docker (Alpine) | Python 3, Node.js, and Bash runtimes |

<h2>Documentation</h2>

| Resource | Link |
|----------|------|
| Full Documentation | [reason-db.devdoc.sh](https://reason-db.devdoc.sh) |
| Quick Start Guide | [reason-db.devdoc.sh/documentation/page/quickstart](https://reason-db.devdoc.sh/documentation/page/quickstart) |
| Core Concepts | [reason-db.devdoc.sh/documentation/page/concepts](https://reason-db.devdoc.sh/documentation/page/concepts) |
| Configuration | [guides/configuration](./docs/guides/configuration.mdx) |
| **Benchmarks** | [`docs/benchmarks.md`](./docs/benchmarks.md) · [result files](./benches/results/) |
| **Contributing** | [Contributing guide](CONTRIBUTING.md) · [docs](https://reason-db.devdoc.sh/documentation/page/guides/contributing) |
| Plugin Guide | [reason-db.devdoc.sh/documentation/page/guides/plugins](https://reason-db.devdoc.sh/documentation/page/guides/plugins) |
| API Reference | [reason-db.devdoc.sh/api-reference](https://reason-db.devdoc.sh/api-reference/introduction) |
| Swagger UI | [localhost:4444/swagger-ui](http://localhost:4444/swagger-ui/) *(when server is running)* |

<h2>Community</h2>

Join our growing community for help, ideas, and discussions regarding ReasonDB.

- View our [Blog](https://dev.to/ajainvivek/why-dont-databases-understand-documents-1hk3)
- Star us on [GitHub](https://github.com/reasondb/reasondb)

<h2>Contributing</h2>

We’d love your help. See the **[contributing guide](CONTRIBUTING.md)** for development setup, running tests, and how to submit PRs. You can also read it in the [docs](https://reason-db.devdoc.sh/documentation/page/guides/contributing).

<h2>License</h2>

ReasonDB is source-available under the [ReasonDB License v1.0](./LICENSE).

**You can:**
- Use ReasonDB for any purpose (commercial or non-commercial)
- Modify the source code
- Distribute copies and derivative works
- Use in your own products and services

**You cannot:**
- Offer ReasonDB as a hosted/managed database service (DBaaS)
- Provide ReasonDB's functionality as a service to third parties

Copyright (c) 2026-present [Brainfish Pty Ltd](https://brainfi.sh) — For commercial licensing, please [contact us](mailto:ajain@brainfi.sh).
