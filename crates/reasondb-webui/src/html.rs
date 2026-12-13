//! Minimal HTML helpers (no Askama / Trunk — pure Rust + include_str CSS).

use crate::api::{
    DocumentDetail, HealthResponse, JobStatusResponse, NodeSummary, QueryDocument,
    QueryServerResponse, TableDocumentSummary, TableSummary, TreeNode,
};
use crate::state::ConnectionConfig;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn layout(
    title: &str,
    active: &str,
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    body: &str,
) -> String {
    let status = match health {
        Some(h) => format!(
            "<div class=\"ok\">● {}</div><div>{}</div><div class=\"muted\">{}</div>",
            esc(&h.status),
            esc(&h.version),
            esc(&conn.api_url)
        ),
        None => format!(
            "<div class=\"bad\">● disconnected</div><div class=\"muted\">{}</div>",
            esc(&conn.api_url)
        ),
    };
    let nav = |id: &str, href: &str, label: &str| {
        let cls = if active == id { "active" } else { "" };
        format!("<a class=\"{cls}\" href=\"{href}\">{label}</a>")
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title} · ReasonDB</title>
  <link rel="stylesheet" href="/static/app.css" />
</head>
<body>
  <div class="shell">
    <aside class="sidebar">
      <div class="brand">
        <img src="/static/logo-white.png" alt="ReasonDB" />
        <span>ReasonDB</span>
      </div>
      <nav class="nav">
        {home}
        {tables}
        {query}
        {ingest}
        {connect}
      </nav>
      <div class="conn-pill">{status}</div>
    </aside>
    <main class="main">{body}</main>
  </div>
</body>
</html>"#,
        title = esc(title),
        home = nav("home", "/", "Home"),
        tables = nav("tables", "/tables", "Tables"),
        query = nav("query", "/query", "Query"),
        ingest = nav("ingest", "/ingest", "Ingest"),
        connect = nav("connect", "/connect", "Connect"),
    )
}

pub fn flash_error(msg: &str) -> String {
    format!("<div class=\"flash error\">{}</div>", esc(msg))
}

pub fn flash_ok(msg: &str) -> String {
    format!("<div class=\"flash ok\">{}</div>", esc(msg))
}

pub fn home_page(conn: &ConnectionConfig, health: Option<&HealthResponse>) -> String {
    let body = format!(
        r#"
        <h1 class="page-title">ReasonDB Console</h1>
        <p class="page-sub">Rust-native web UI for browsing tables, ingesting documents, and running RQL.</p>
        <div class="grid-2">
          <div class="card">
            <h3>Connection</h3>
            <p class="meta">API: <span class="mono">{}</span></p>
            <p class="meta">Auth: {}</p>
            <p><a class="btn secondary" href="/connect">Manage connection</a></p>
          </div>
          <div class="card">
            <h3>Quick links</h3>
            <p><a href="/tables">Browse tables</a></p>
            <p><a href="/query">Run RQL query</a></p>
            <p><a href="/ingest">Ingest text document</a></p>
          </div>
        </div>
        "#,
        esc(&conn.api_url),
        if conn.api_key.is_some() {
            "API key set"
        } else {
            "no API key"
        }
    );
    layout("Home", "home", conn, health, &body)
}

pub fn connect_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    flash: Option<&str>,
) -> String {
    let flash_html = flash.map(flash_ok).unwrap_or_default();
    let key_val = conn.api_key.clone().unwrap_or_default();
    let body = format!(
        r#"
        <h1 class="page-title">Connect</h1>
        <p class="page-sub">Point this UI at a ReasonDB server. Settings are stored in cookies for this browser.</p>
        {flash_html}
        <div class="card">
          <form method="post" action="/connect">
            <div class="row">
              <div class="field">
                <label for="api_url">API base URL</label>
                <input id="api_url" name="api_url" type="text" value="{api_url}" required />
              </div>
              <div class="field">
                <label for="api_key">API key (optional)</label>
                <input id="api_key" name="api_key" type="password" value="{api_key}" autocomplete="off" />
              </div>
            </div>
            <p style="margin-top:1rem"><button class="btn" type="submit">Save &amp; test</button></p>
          </form>
        </div>
        "#,
        api_url = esc(&conn.api_url),
        api_key = esc(&key_val),
    );
    layout("Connect", "connect", conn, health, &body)
}

pub fn tables_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    tables: &[TableSummary],
    flash: Option<&str>,
    err: Option<&str>,
) -> String {
    let mut rows = String::new();
    for t in tables {
        rows.push_str(&format!(
            "<tr><td><a href=\"/tables/{id}\">{name}</a></td><td class=\"mono\">{id}</td><td>{docs}</td><td>{nodes}</td><td class=\"muted\">{desc}</td></tr>",
            id = esc(&t.id),
            name = esc(&t.name),
            docs = t.document_count,
            nodes = t.total_nodes,
            desc = esc(t.description.as_deref().unwrap_or("")),
        ));
    }
    if rows.is_empty() {
        rows.push_str("<tr><td colspan=\"5\" class=\"muted\">No tables yet.</td></tr>");
    }
    let flash_html = flash.map(flash_ok).unwrap_or_default();
    let err_html = err.map(flash_error).unwrap_or_default();
    let body = format!(
        r#"
        <h1 class="page-title">Tables</h1>
        <p class="page-sub">Create and browse ReasonDB tables.</p>
        {flash_html}{err_html}
        <div class="card">
          <form method="post" action="/tables">
            <div class="row">
              <div class="field">
                <label for="name">Name</label>
                <input id="name" name="name" type="text" required placeholder="my_table" />
              </div>
              <div class="field">
                <label for="description">Description</label>
                <input id="description" name="description" type="text" placeholder="optional" />
              </div>
              <button class="btn" type="submit">Create</button>
            </div>
          </form>
        </div>
        <div class="card">
          <table class="data">
            <thead><tr><th>Name</th><th>ID</th><th>Docs</th><th>Nodes</th><th>Description</th></tr></thead>
            <tbody>{rows}</tbody>
          </table>
        </div>
        "#
    );
    layout("Tables", "tables", conn, health, &body)
}

pub fn table_detail_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    table_id: &str,
    table_name: &str,
    docs: &[TableDocumentSummary],
    err: Option<&str>,
) -> String {
    let mut rows = String::new();
    for d in docs {
        rows.push_str(&format!(
            "<tr><td><a href=\"/documents/{id}\">{title}</a></td><td class=\"mono\">{id}</td><td>{nodes}</td><td class=\"muted\">{created}</td></tr>",
            id = esc(&d.id),
            title = esc(&d.title),
            nodes = d.total_nodes,
            created = esc(d.created_at.as_deref().unwrap_or("")),
        ));
    }
    if rows.is_empty() {
        rows.push_str(
            "<tr><td colspan=\"4\" class=\"muted\">No documents in this table.</td></tr>",
        );
    }
    let err_html = err.map(flash_error).unwrap_or_default();
    let body = format!(
        r#"
        <h1 class="page-title">{name}</h1>
        <p class="page-sub mono">{table_id}</p>
        {err_html}
        <p><a href="/ingest?table={enc}">Ingest into this table</a> · <a href="/query">Query</a></p>
        <div class="card">
          <table class="data">
            <thead><tr><th>Title</th><th>ID</th><th>Nodes</th><th>Created</th></tr></thead>
            <tbody>{rows}</tbody>
          </table>
        </div>
        "#,
        name = esc(table_name),
        table_id = esc(table_id),
        enc = urlencoding_lite(table_name),
    );
    layout(table_name, "tables", conn, health, &body)
}

fn urlencoding_lite(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn render_tree(node: &TreeNode) -> String {
    let mut out = String::new();
    out.push_str("<li>");
    out.push_str(&esc(&node.title));
    if node.is_leaf {
        out.push_str("<span class=\"badge\">leaf</span>");
    } else {
        out.push_str(&format!("<span class=\"badge\">d{}</span>", node.depth));
    }
    if !node.children.is_empty() {
        out.push_str("<ul>");
        for child in &node.children {
            out.push_str(&render_tree(child));
        }
        out.push_str("</ul>");
    }
    out.push_str("</li>");
    out
}

pub fn document_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    doc: &DocumentDetail,
    nodes: &[NodeSummary],
    tree: Option<&TreeNode>,
    err: Option<&str>,
) -> String {
    let err_html = err.map(flash_error).unwrap_or_default();
    let tree_html = match tree {
        Some(t) => format!("<ul>{}</ul>", render_tree(t)),
        None => "<p class=\"muted\">Tree unavailable.</p>".into(),
    };
    let mut node_rows = String::new();
    for n in nodes {
        node_rows.push_str(&format!(
            "<tr><td class=\"mono\">{id}</td><td>{title}</td><td>{depth}</td><td>{leaf}</td><td class=\"muted\">{summary}</td></tr>",
            id = esc(&n.id),
            title = esc(&n.title),
            depth = n.depth,
            leaf = if n.is_leaf { "yes" } else { "no" },
            summary = esc(&n.summary),
        ));
    }
    let body = format!(
        r#"
        <h1 class="page-title">{title}</h1>
        <p class="page-sub mono">{id}</p>
        {err_html}
        <div class="card">
          <p class="meta">Nodes: {total} · Max depth: {depth}</p>
          <p class="meta">Source: {source}</p>
        </div>
        <div class="grid-2">
          <div class="card">
            <h3>Node tree</h3>
            <div class="tree">{tree_html}</div>
          </div>
          <div class="card">
            <h3>Nodes ({count})</h3>
            <table class="data nodes">
              <thead><tr><th>ID</th><th>Title</th><th>Depth</th><th>Leaf</th><th>Summary</th></tr></thead>
              <tbody>{node_rows}</tbody>
            </table>
          </div>
        </div>
        "#,
        title = esc(&doc.title),
        id = esc(&doc.id),
        total = doc.total_nodes,
        depth = doc.max_depth,
        source = esc(doc.source_path.as_deref().unwrap_or("—")),
        count = nodes.len(),
    );
    layout(&doc.title, "tables", conn, health, &body)
}

pub fn ingest_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    tables: &[TableSummary],
    selected_table: &str,
    job: Option<&JobStatusResponse>,
    err: Option<&str>,
) -> String {
    let mut options = String::new();
    for t in tables {
        let sel = if t.name == selected_table || t.id == selected_table {
            "selected"
        } else {
            ""
        };
        options.push_str(&format!(
            "<option value=\"{name}\" {sel}>{name}</option>",
            name = esc(&t.name),
        ));
    }
    let result_html = if let Some(j) = job {
        let mut s = format!(
            "<div class=\"flash ok\">Job <span class=\"mono\">{}</span> — status: <strong>{}</strong>",
            esc(&j.job_id),
            esc(&j.status)
        );
        if let Some(p) = &j.progress {
            s.push_str(&format!(" · {}", esc(p)));
        }
        if let Some(r) = &j.result {
            s.push_str(&format!(
                "<br/>Document <a href=\"/documents/{}\">{}</a> ({} nodes)",
                esc(&r.document_id),
                esc(&r.title),
                r.total_nodes
            ));
        }
        if let Some(e) = &j.error {
            s.push_str(&format!("<br/>Error: {}", esc(e)));
        }
        s.push_str("</div>");
        s
    } else {
        String::new()
    };
    let err_html = err.map(flash_error).unwrap_or_default();
    let body = format!(
        r#"
        <h1 class="page-title">Ingest</h1>
        <p class="page-sub">Ingest a text/markdown document into a table (no LLM summaries by default).</p>
        {err_html}{result_html}
        <div class="card">
          <form method="post" action="/ingest">
            <div class="row">
              <div class="field">
                <label for="table">Table</label>
                <select id="table" name="table" required>{options}</select>
              </div>
              <div class="field">
                <label for="title">Title</label>
                <input id="title" name="title" type="text" required />
              </div>
              <div class="field">
                <label for="chunk_strategy">Chunk strategy</label>
                <select id="chunk_strategy" name="chunk_strategy">
                  <option value="markdown_aware" selected>markdown_aware</option>
                  <option value="agentic">agentic</option>
                </select>
              </div>
              <div class="field-check">
                <input id="generate_summaries" name="generate_summaries" type="checkbox" value="true" />
                <label for="generate_summaries">Generate summaries (requires LLM)</label>
              </div>
            </div>
            <div style="margin-top:0.85rem">
              <label for="content">Content</label>
              <textarea id="content" name="content" required placeholder="Markdown document body"></textarea>
            </div>
            <p style="margin-top:1rem"><button class="btn" type="submit">Ingest</button></p>
          </form>
        </div>
        "#
    );
    layout("Ingest", "ingest", conn, health, &body)
}

pub fn query_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    query: &str,
    result: Option<&QueryServerResponse>,
    err: Option<&str>,
) -> String {
    let err_html = err.map(flash_error).unwrap_or_default();
    let result_html = match result {
        Some(r) => render_query_results(r),
        None => String::new(),
    };
    let body = format!(
        r#"
        <h1 class="page-title">Query</h1>
        <p class="page-sub">Execute RQL against the connected ReasonDB server. Example: <span class="mono">SELECT * FROM my_table SEARCH 'keyword' LIMIT 5</span></p>
        {err_html}
        <div class="card">
          <form method="post" action="/query">
            <label for="query">RQL</label>
            <textarea id="query" name="query" required>{query}</textarea>
            <p style="margin-top:1rem"><button class="btn" type="submit">Run query</button></p>
          </form>
        </div>
        {result_html}
        "#,
        query = esc(query),
    );
    layout("Query", "query", conn, health, &body)
}

fn render_query_results(r: &QueryServerResponse) -> String {
    let mut rows = String::new();
    for (i, doc) in r.documents.iter().enumerate() {
        rows.push_str(&render_query_doc(i + 1, doc));
    }
    if rows.is_empty() {
        rows.push_str("<tr><td colspan=\"4\" class=\"muted\">No documents returned.</td></tr>");
    }
    format!(
        r#"
        <div class="card">
          <p class="meta">{total} result(s) in {ms}ms{trace}</p>
          <table class="data">
            <thead><tr><th>#</th><th>Title</th><th>Score / Confidence</th><th>Matched nodes</th></tr></thead>
            <tbody>{rows}</tbody>
          </table>
        </div>
        "#,
        total = r.total_count,
        ms = r.execution_time_ms,
        trace = r
            .trace_id
            .as_ref()
            .map(|t| format!(" · trace <span class=\"mono\">{}</span>", esc(t)))
            .unwrap_or_default(),
    )
}

fn render_query_doc(n: usize, doc: &QueryDocument) -> String {
    let score = doc
        .score
        .map(|s| format!("{s:.3}"))
        .or_else(|| doc.confidence.map(|c| format!("{c:.3}")))
        .unwrap_or_else(|| "—".into());
    let matched = doc
        .matched_nodes
        .as_ref()
        .map(|nodes| {
            nodes
                .iter()
                .take(3)
                .map(|m| {
                    format!(
                        "<div><strong>{}</strong><div class=\"muted\">{}</div></div>",
                        esc(m.title.as_deref().unwrap_or("(node)")),
                        esc(&m
                            .content
                            .as_deref()
                            .unwrap_or("")
                            .chars()
                            .take(160)
                            .collect::<String>())
                    )
                })
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_else(|| "—".into());
    format!(
        "<tr><td>{n}</td><td><a href=\"/documents/{id}\">{title}</a><div class=\"mono muted\">{id}</div></td><td>{score}</td><td>{matched}</td></tr>",
        id = esc(&doc.id),
        title = esc(&doc.title),
    )
}
