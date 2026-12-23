//! Minimal HTML helpers (no Askama / Trunk — pure Rust + include_str CSS).

use crate::api::{
    ApiKeyInfo, BackupResponse, ClusterStatusResponse, CreateKeyResponse, DocumentDetail,
    HealthResponse, JobStatusResponse, NodeInfo, NodeSummary, PluginInfo, QueryDocument,
    QueryServerResponse, TableDocumentSummary, TableSummary, TreeNode,
};
use crate::state::ConnectionConfig;
use serde_json::Value;

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn nav_link(active: &str, id: &str, href: &str, label: &str) -> String {
    let cls = if active == id { "active" } else { "" };
    format!("<a class=\"{cls}\" href=\"{href}\">{label}</a>")
}

fn nav_section(title: &str, links: &str) -> String {
    format!(
        r#"<div class="nav-section"><div class="nav-label">{title}</div>{links}</div>"#,
        title = esc(title),
        links = links
    )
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

    let overview = nav_section(
        "Overview",
        &[
            nav_link(active, "home", "/", "Dashboard"),
            nav_link(active, "cluster", "/cluster", "Cluster"),
            nav_link(active, "metrics", "/metrics", "Metrics"),
        ]
        .join("\n"),
    );
    let data = nav_section(
        "Data",
        &[
            nav_link(active, "tables", "/tables", "Tables"),
            nav_link(active, "query", "/query", "Query"),
            nav_link(active, "ingest", "/ingest", "Ingest"),
            nav_link(active, "jobs", "/jobs", "Jobs"),
        ]
        .join("\n"),
    );
    let ops = nav_section(
        "Operations",
        &[
            nav_link(active, "backups", "/backups", "Backups"),
            nav_link(active, "auth", "/auth", "API Keys"),
            nav_link(active, "config", "/config", "Config"),
            nav_link(active, "plugins", "/plugins", "Plugins"),
        ]
        .join("\n"),
    );
    let setup = nav_section(
        "Setup",
        &[
            nav_link(active, "deploy", "/deploy", "Deploy"),
            nav_link(active, "connect", "/connect", "Connect"),
        ]
        .join("\n"),
    );

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title} · ReasonDB Cluster Console</title>
  <link rel="stylesheet" href="/static/app.css" />
</head>
<body>
  <div class="shell">
    <aside class="sidebar">
      <div class="brand">
        <img src="/static/logo-white.png" alt="ReasonDB" />
        <div>
          <span>ReasonDB</span>
          <div class="brand-sub">Cluster Console</div>
        </div>
      </div>
      <nav class="nav">
        {overview}
        {data}
        {ops}
        {setup}
      </nav>
      <div class="conn-pill">{status}</div>
    </aside>
    <main class="main">{body}</main>
  </div>
</body>
</html>"#,
        title = esc(title),
    )
}

pub fn flash_error(msg: &str) -> String {
    format!("<div class=\"flash error\">{}</div>", esc(msg))
}

pub fn flash_ok(msg: &str) -> String {
    format!("<div class=\"flash ok\">{}</div>", esc(msg))
}

fn fmt_opt_u64(v: Option<u64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "—".into())
}

fn fmt_opt_str(v: Option<&str>) -> String {
    v.filter(|s| !s.is_empty())
        .map(esc)
        .unwrap_or_else(|| "—".into())
}

fn quorum_badge(enabled: bool, has_quorum: bool) -> String {
    if !enabled {
        return "<span class=\"badge badge-neutral\">Standalone</span>".into();
    }
    if has_quorum {
        "<span class=\"badge badge-ok\">Healthy / Quorum</span>".into()
    } else {
        "<span class=\"badge badge-bad\">No Quorum</span>".into()
    }
}

fn clustering_badge(enabled: bool) -> String {
    if enabled {
        "<span class=\"badge badge-info\">Clustering</span>".into()
    } else {
        "<span class=\"badge badge-neutral\">Standalone</span>".into()
    }
}

fn topology_svg(nodes: &[NodeInfo], leader_id: Option<&str>) -> String {
    if nodes.is_empty() {
        return r#"<p class="muted">No nodes to display.</p>"#.into();
    }

    let n = nodes.len();
    let width = 640.0_f64;
    let height = 280.0_f64;
    let cx = width / 2.0;
    let cy = height / 2.0;
    let radius = if n == 1 { 0.0 } else { 95.0 };

    let mut circles = String::new();
    let mut labels = String::new();
    let mut edges = String::new();

    let leader_idx = nodes
        .iter()
        .position(|node| node.is_leader || leader_id == Some(node.id.as_str()))
        .unwrap_or(0);

    for (i, node) in nodes.iter().enumerate() {
        let angle = if n == 1 {
            -std::f64::consts::FRAC_PI_2
        } else {
            -std::f64::consts::FRAC_PI_2 + (i as f64) * (std::f64::consts::TAU / n as f64)
        };
        let x = cx + radius * angle.cos();
        let y = cy + radius * angle.sin();
        let is_leader = i == leader_idx;
        let fill = if is_leader { "#fa5053" } else { "#27272a" };
        let stroke = if node.status.to_ascii_lowercase().contains("unhealthy")
            || node.status.to_ascii_lowercase().contains("down")
        {
            "#f87171"
        } else if is_leader {
            "#ff8a8c"
        } else {
            "#3f3f46"
        };
        let role = if is_leader { "Leader" } else { "Follower" };

        if is_leader && n > 1 {
            // edges drawn from leader to others after loop
        } else if n > 1 && !is_leader {
            let la = if n == 1 {
                -std::f64::consts::FRAC_PI_2
            } else {
                -std::f64::consts::FRAC_PI_2
                    + (leader_idx as f64) * (std::f64::consts::TAU / n as f64)
            };
            let lx = cx + radius * la.cos();
            let ly = cy + radius * la.sin();
            edges.push_str(&format!(
                r#"<line x1="{lx:.1}" y1="{ly:.1}" x2="{x:.1}" y2="{y:.1}" class="topo-edge" />"#
            ));
        }

        circles.push_str(&format!(
            r#"<circle cx="{x:.1}" cy="{y:.1}" r="28" fill="{fill}" stroke="{stroke}" stroke-width="2" />"#
        ));
        labels.push_str(&format!(
            r#"<text x="{x:.1}" y="{label_y:.1}" text-anchor="middle" class="topo-label">{name}</text>
               <text x="{x:.1}" y="{role_y:.1}" text-anchor="middle" class="topo-role">{role} · {status}</text>"#,
            label_y = y + 48.0,
            role_y = y + 64.0,
            name = esc(if node.name.is_empty() {
                &node.id
            } else {
                &node.name
            }),
            role = esc(role),
            status = esc(&node.status),
        ));
    }

    format!(
        r#"<svg class="topology" viewBox="0 0 {width} {height}" role="img" aria-label="Raft topology">
  <rect width="100%" height="100%" fill="transparent" />
  {edges}
  {circles}
  {labels}
</svg>"#
    )
}

fn render_cluster_card(status: &ClusterStatusResponse) -> String {
    format!(
        r#"
        <div class="stat-grid">
          <div class="stat">
            <div class="stat-label">Cluster</div>
            <div class="stat-value">{name}</div>
            <div class="stat-meta">{mode}</div>
          </div>
          <div class="stat">
            <div class="stat-label">Quorum</div>
            <div class="stat-value">{quorum}</div>
            <div class="stat-meta">Term {term}</div>
          </div>
          <div class="stat">
            <div class="stat-label">Leader</div>
            <div class="stat-value mono">{leader}</div>
            <div class="stat-meta">Role {role}</div>
          </div>
          <div class="stat">
            <div class="stat-label">Log</div>
            <div class="stat-value mono">{commit} / {applied}</div>
            <div class="stat-meta">commit · last applied</div>
          </div>
        </div>
        "#,
        name = esc(&status.cluster_name),
        mode = clustering_badge(status.enabled),
        quorum = quorum_badge(status.enabled, status.has_quorum),
        term = fmt_opt_u64(status.term),
        leader = fmt_opt_str(status.leader_id.as_deref()),
        role = fmt_opt_str(status.role.as_deref()),
        commit = fmt_opt_u64(status.commit_index),
        applied = fmt_opt_u64(status.last_applied),
    )
}

fn render_nodes_table(nodes: &[NodeInfo], allow_remove: bool) -> String {
    let mut rows = String::new();
    for n in nodes {
        let remove = if allow_remove && !n.is_leader {
            format!(
                r#"<form method="post" action="/cluster/nodes/remove" class="inline-form" onsubmit="return confirm('Remove node {id}?');">
                    <input type="hidden" name="node_id" value="{id}" />
                    <button class="btn secondary btn-sm" type="submit">Remove</button>
                   </form>"#,
                id = esc(&n.id),
            )
        } else {
            "—".into()
        };
        rows.push_str(&format!(
            r#"<tr>
              <td class="mono">{id}</td>
              <td>{name}</td>
              <td>{role}</td>
              <td>{status}</td>
              <td class="mono">{api}</td>
              <td class="mono">{raft}</td>
              <td>{reads}</td>
              <td class="mono">{hb}</td>
              <td>{remove}</td>
            </tr>"#,
            id = esc(&n.id),
            name = esc(if n.name.is_empty() { &n.id } else { &n.name }),
            role = esc(&n.role),
            status = esc(&n.status),
            api = esc(&n.api_addr),
            raft = esc(&n.raft_addr),
            reads = if n.can_serve_reads { "yes" } else { "no" },
            hb = n.last_heartbeat,
        ));
    }
    if rows.is_empty() {
        rows.push_str(r#"<tr><td colspan="9" class="muted">No nodes.</td></tr>"#);
    }
    format!(
        r#"<table class="data">
          <thead>
            <tr>
              <th>ID</th><th>Name</th><th>Role</th><th>Status</th>
              <th>API</th><th>Raft</th><th>Reads</th><th>Heartbeat</th><th></th>
            </tr>
          </thead>
          <tbody>{rows}</tbody>
        </table>"#
    )
}

pub fn home_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    cluster: Option<&ClusterStatusResponse>,
    nodes: &[NodeInfo],
    table_count: Option<u64>,
    err: Option<&str>,
) -> String {
    let err_html = err.map(flash_error).unwrap_or_default();
    let cluster_html = match cluster {
        Some(s) => render_cluster_card(s),
        None => {
            r#"<p class="muted">Cluster status unavailable. Check Connect settings.</p>"#.into()
        }
    };
    let topo = match cluster {
        Some(s) => topology_svg(nodes, s.leader_id.as_deref()),
        None => String::new(),
    };
    let tables = table_count
        .map(|n| n.to_string())
        .unwrap_or_else(|| "—".into());

    let body = format!(
        r#"
        <h1 class="page-title">Dashboard</h1>
        <p class="page-sub">Live view of this ReasonDB deployment — cluster health, data plane, and operator shortcuts.</p>
        {err_html}
        <div class="card">
          <div class="card-head">
            <h3>Cluster overview</h3>
            <a class="btn secondary btn-sm" href="/cluster">Open cluster</a>
          </div>
          {cluster_html}
        </div>
        <div class="grid-2">
          <div class="card">
            <h3>Raft topology</h3>
            {topo}
          </div>
          <div class="card">
            <h3>At a glance</h3>
            <p class="meta">API: <span class="mono">{api}</span></p>
            <p class="meta">Auth cookie: {auth}</p>
            <p class="meta">Tables: <strong>{tables}</strong></p>
            <p class="meta">Nodes: <strong>{nodes}</strong></p>
            <div class="btn-row">
              <a class="btn secondary" href="/tables">Tables</a>
              <a class="btn secondary" href="/query">Query</a>
              <a class="btn secondary" href="/deploy">Deploy</a>
            </div>
          </div>
        </div>
        "#,
        api = esc(&conn.api_url),
        auth = if conn.api_key.is_some() {
            "API key set"
        } else {
            "no API key"
        },
        nodes = nodes.len(),
    );
    layout("Dashboard", "home", conn, health, &body)
}

pub fn cluster_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    status: Option<&ClusterStatusResponse>,
    nodes: &[NodeInfo],
    flash: Option<&str>,
    err: Option<&str>,
) -> String {
    let flash_html = flash.map(flash_ok).unwrap_or_default();
    let err_html = err.map(flash_error).unwrap_or_default();
    let enabled = status.map(|s| s.enabled).unwrap_or(false);
    let is_leader = status
        .and_then(|s| s.role.as_deref())
        .map(|r| r.eq_ignore_ascii_case("leader"))
        .unwrap_or(false);

    let notice = if !enabled {
        r#"<div class="flash">Clustering is disabled on this server (standalone mode). Add/Remove node require a Raft cluster with this node as leader.</div>"#
    } else if !is_leader {
        r#"<div class="flash">This node is not the Raft leader. Membership changes must be submitted to the leader.</div>"#
    } else {
        ""
    };

    let card = status
        .map(render_cluster_card)
        .unwrap_or_else(|| r#"<p class="muted">Status unavailable.</p>"#.into());
    let topo = status
        .map(|s| topology_svg(nodes, s.leader_id.as_deref()))
        .unwrap_or_default();
    let table = render_nodes_table(nodes, enabled && is_leader);

    let body = format!(
        r#"
        <h1 class="page-title">Cluster</h1>
        <p class="page-sub">Raft membership, quorum, and topology for this deployment.</p>
        {flash_html}{err_html}{notice}
        <div class="card">{card}</div>
        <div class="card">
          <h3>Topology</h3>
          {topo}
        </div>
        <div class="card">
          <div class="card-head">
            <h3>Nodes</h3>
          </div>
          {table}
        </div>
        <div class="card">
          <h3>Add node</h3>
          <p class="page-sub" style="margin-bottom:0.85rem">POST <span class="mono">/v1/cluster/nodes/add</span> — requires clustering enabled and leadership.</p>
          <form method="post" action="/cluster/nodes/add">
            <div class="row">
              <div class="field">
                <label for="node_id">Node ID</label>
                <input id="node_id" name="node_id" type="text" required placeholder="node-4" />
              </div>
              <div class="field">
                <label for="raft_addr">Raft address</label>
                <input id="raft_addr" name="raft_addr" type="text" required placeholder="10.0.0.4:4445" />
              </div>
              <div class="field">
                <label for="api_addr">API address (optional)</label>
                <input id="api_addr" name="api_addr" type="text" placeholder="10.0.0.4:4444" />
              </div>
              <button class="btn" type="submit">Add node</button>
            </div>
          </form>
        </div>
        "#
    );
    layout("Cluster", "cluster", conn, health, &body)
}

pub fn backups_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    backups: &[BackupResponse],
    flash: Option<&str>,
    err: Option<&str>,
) -> String {
    let flash_html = flash.map(flash_ok).unwrap_or_default();
    let err_html = err.map(flash_error).unwrap_or_default();
    let mut rows = String::new();
    for b in backups {
        rows.push_str(&format!(
            r#"<tr>
              <td class="mono">{id}</td>
              <td>{ty}</td>
              <td>{created}</td>
              <td>{tables}</td>
              <td>{docs}</td>
              <td>{nodes}</td>
              <td>{size}</td>
              <td class="muted">{desc}</td>
              <td class="actions">
                <form method="post" action="/backups/{id}/verify" class="inline-form"><button class="btn secondary btn-sm" type="submit">Verify</button></form>
                <form method="post" action="/backups/{id}/restore" class="inline-form">
                  <input type="hidden" name="target_path" value="restore-{id}" />
                  <input type="hidden" name="overwrite" value="false" />
                  <button class="btn secondary btn-sm" type="submit">Restore</button>
                </form>
              </td>
            </tr>"#,
            id = esc(&b.id),
            ty = esc(&b.backup_type),
            created = esc(&b.created_at),
            tables = b.table_count,
            docs = b.document_count,
            nodes = b.node_count,
            size = b.size_bytes,
            desc = esc(b.description.as_deref().unwrap_or("")),
        ));
    }
    if rows.is_empty() {
        rows.push_str(r#"<tr><td colspan="9" class="muted">No backups yet.</td></tr>"#);
    }

    let body = format!(
        r#"
        <h1 class="page-title">Backups</h1>
        <p class="page-sub">Create, inspect, verify, and restore database backups.</p>
        {flash_html}{err_html}
        <div class="card">
          <h3>Create backup</h3>
          <form method="post" action="/backups">
            <div class="row">
              <div class="field">
                <label for="backup_type">Type</label>
                <select id="backup_type" name="backup_type">
                  <option value="full" selected>full</option>
                  <option value="incremental">incremental</option>
                </select>
              </div>
              <div class="field">
                <label for="description">Description</label>
                <input id="description" name="description" type="text" placeholder="optional" />
              </div>
              <div class="field-check">
                <input id="verify" name="verify" type="checkbox" value="true" checked />
                <label for="verify">Verify after create</label>
              </div>
              <button class="btn" type="submit">Create</button>
            </div>
          </form>
        </div>
        <div class="card">
          <table class="data">
            <thead>
              <tr>
                <th>ID</th><th>Type</th><th>Created</th><th>Tables</th>
                <th>Docs</th><th>Nodes</th><th>Bytes</th><th>Description</th><th></th>
              </tr>
            </thead>
            <tbody>{rows}</tbody>
          </table>
        </div>
        "#
    );
    layout("Backups", "backups", conn, health, &body)
}

pub fn auth_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    keys: &[ApiKeyInfo],
    created: Option<&CreateKeyResponse>,
    flash: Option<&str>,
    err: Option<&str>,
) -> String {
    let flash_html = flash.map(flash_ok).unwrap_or_default();
    let err_html = err.map(flash_error).unwrap_or_default();
    let created_html = created
        .map(|c| {
            format!(
                r#"<div class="flash ok">
                  Created key <strong>{}</strong> (<span class="mono">{}</span>).
                  Copy the secret now — it is shown only once:<br/>
                  <code class="secret">{}</code>
                  <div class="muted" style="margin-top:0.5rem">{}</div>
                </div>"#,
                esc(&c.name),
                esc(&c.id),
                esc(&c.key),
                esc(&c.warning),
            )
        })
        .unwrap_or_default();

    let mut rows = String::new();
    for k in keys {
        rows.push_str(&format!(
            r#"<tr>
              <td>{name}</td>
              <td class="mono">{id}</td>
              <td class="mono">{prefix}</td>
              <td>{env}</td>
              <td>{perms}</td>
              <td>{active}</td>
              <td>{usage}</td>
              <td>
                <form method="post" action="/auth/keys/{id}/revoke" class="inline-form" onsubmit="return confirm('Revoke this key?');">
                  <button class="btn secondary btn-sm" type="submit">Revoke</button>
                </form>
              </td>
            </tr>"#,
            name = esc(&k.name),
            id = esc(&k.id),
            prefix = esc(&k.key_prefix_hint),
            env = esc(&k.environment),
            perms = esc(&k.permissions.join(", ")),
            active = if k.is_active { "yes" } else { "no" },
            usage = k.usage_count,
        ));
    }
    if rows.is_empty() {
        rows.push_str(
            r#"<tr><td colspan="8" class="muted">No API keys (auth may be disabled).</td></tr>"#,
        );
    }

    let body = format!(
        r#"
        <h1 class="page-title">API Keys</h1>
        <p class="page-sub">Manage ReasonDB API keys. Requires admin auth when <span class="mono">REASONDB_AUTH_ENABLED</span> is on.</p>
        {flash_html}{err_html}{created_html}
        <div class="card">
          <h3>Create key</h3>
          <form method="post" action="/auth/keys">
            <div class="row">
              <div class="field">
                <label for="name">Name</label>
                <input id="name" name="name" type="text" required placeholder="ops-console" />
              </div>
              <div class="field">
                <label for="environment">Environment</label>
                <select id="environment" name="environment">
                  <option value="test" selected>test</option>
                  <option value="live">live</option>
                </select>
              </div>
              <div class="field">
                <label for="permissions">Permissions</label>
                <input id="permissions" name="permissions" type="text" placeholder="read,write,query,ingest,admin" />
              </div>
              <div class="field">
                <label for="description">Description</label>
                <input id="description" name="description" type="text" />
              </div>
              <button class="btn" type="submit">Create</button>
            </div>
          </form>
        </div>
        <div class="card">
          <table class="data">
            <thead>
              <tr>
                <th>Name</th><th>ID</th><th>Prefix</th><th>Env</th>
                <th>Permissions</th><th>Active</th><th>Usage</th><th></th>
              </tr>
            </thead>
            <tbody>{rows}</tbody>
          </table>
        </div>
        "#
    );
    layout("API Keys", "auth", conn, health, &body)
}

pub fn jobs_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    jobs: &[JobStatusResponse],
    err: Option<&str>,
) -> String {
    let err_html = err.map(flash_error).unwrap_or_default();
    let mut rows = String::new();
    for j in jobs {
        let result = j
            .result
            .as_ref()
            .map(|r| {
                format!(
                    r#"<a href="/documents/{}">{}</a>"#,
                    esc(&r.document_id),
                    esc(&r.title)
                )
            })
            .or_else(|| j.error.as_ref().map(|e| esc(e)))
            .unwrap_or_else(|| "—".into());
        rows.push_str(&format!(
            r#"<tr>
              <td class="mono">{id}</td>
              <td><span class="badge">{status}</span></td>
              <td>{progress}</td>
              <td>{result}</td>
              <td class="muted">{created}</td>
              <td class="muted">{updated}</td>
            </tr>"#,
            id = esc(&j.job_id),
            status = esc(&j.status),
            progress = esc(j.progress.as_deref().unwrap_or("—")),
            created = esc(j.created_at.as_deref().unwrap_or("")),
            updated = esc(j.updated_at.as_deref().unwrap_or("")),
        ));
    }
    if rows.is_empty() {
        rows.push_str(r#"<tr><td colspan="6" class="muted">No recent jobs.</td></tr>"#);
    }

    let body = format!(
        r#"
        <h1 class="page-title">Jobs</h1>
        <p class="page-sub">Recent ingest and background jobs from <span class="mono">/v1/jobs</span>.</p>
        {err_html}
        <div class="card">
          <table class="data">
            <thead>
              <tr><th>Job ID</th><th>Status</th><th>Progress</th><th>Result</th><th>Created</th><th>Updated</th></tr>
            </thead>
            <tbody>{rows}</tbody>
          </table>
        </div>
        "#
    );
    layout("Jobs", "jobs", conn, health, &body)
}

pub fn metrics_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    metrics: Option<&str>,
    err: Option<&str>,
) -> String {
    let err_html = err.map(flash_error).unwrap_or_default();
    let body_block = match metrics {
        Some(m) => format!("<pre class=\"code-block\">{}</pre>", esc(m)),
        None => r#"<p class="muted">Metrics unavailable.</p>"#.into(),
    };
    let body = format!(
        r#"
        <h1 class="page-title">Metrics</h1>
        <p class="page-sub">Prometheus exposition from <span class="mono">GET /metrics</span>.</p>
        {err_html}
        <div class="card">{body_block}</div>
        "#
    );
    layout("Metrics", "metrics", conn, health, &body)
}

pub fn config_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    config: Option<&Value>,
    err: Option<&str>,
) -> String {
    let err_html = err.map(flash_error).unwrap_or_default();
    let pretty = config
        .map(|v| serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string()))
        .unwrap_or_default();
    let body_block = if pretty.is_empty() {
        r#"<p class="muted">No LLM config returned. Secrets are masked by the server when present.</p>"#
            .into()
    } else {
        format!("<pre class=\"code-block\">{}</pre>", esc(&pretty))
    };
    let body = format!(
        r#"
        <h1 class="page-title">Config</h1>
        <p class="page-sub">Active LLM settings from <span class="mono">GET /v1/config/llm</span> (API keys masked).</p>
        {err_html}
        <div class="card">{body_block}</div>
        "#
    );
    layout("Config", "config", conn, health, &body)
}

pub fn plugins_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    plugins: &[PluginInfo],
    enabled: Option<bool>,
    err: Option<&str>,
) -> String {
    let err_html = err.map(flash_error).unwrap_or_default();
    let enabled_label = match enabled {
        Some(true) => "enabled",
        Some(false) => "disabled",
        None => "unknown",
    };
    let mut rows = String::new();
    for p in plugins {
        rows.push_str(&format!(
            r#"<tr>
              <td>{name}</td>
              <td class="mono">{version}</td>
              <td>{kind}</td>
              <td>{formats}</td>
              <td>{urls}</td>
              <td>{priority}</td>
              <td class="muted">{desc}</td>
            </tr>"#,
            name = esc(&p.name),
            version = esc(&p.version),
            kind = esc(&p.kind),
            formats = esc(&p.formats.join(", ")),
            urls = if p.handles_urls { "yes" } else { "no" },
            priority = p.priority,
            desc = esc(&p.description),
        ));
    }
    if rows.is_empty() {
        rows.push_str(r#"<tr><td colspan="7" class="muted">No plugins loaded.</td></tr>"#);
    }
    let body = format!(
        r#"
        <h1 class="page-title">Plugins</h1>
        <p class="page-sub">Extraction plugins currently loaded ({enabled_label}).</p>
        {err_html}
        <div class="card">
          <table class="data">
            <thead>
              <tr><th>Name</th><th>Version</th><th>Kind</th><th>Formats</th><th>URLs</th><th>Priority</th><th>Description</th></tr>
            </thead>
            <tbody>{rows}</tbody>
          </table>
        </div>
        "#
    );
    layout("Plugins", "plugins", conn, health, &body)
}

pub fn deploy_page(conn: &ConnectionConfig, health: Option<&HealthResponse>) -> String {
    let aws = "https://console.aws.amazon.com/cloudformation/home#/stacks/create/review?stackName=reasondb&templateURL=https://raw.githubusercontent.com/brainfish-ai/ReasonDB/main/deploy/aws/cloudformation/reasondb.yaml";
    let gcp = "https://deploy.cloud.run/?git_repo=https://github.com/brainfish-ai/ReasonDB&dir=deploy/gcp/cloud-run";
    let azure = "https://portal.azure.com/#create/Microsoft.Template/uri/https%3A%2F%2Fraw.githubusercontent.com%2Fbrainfish-ai%2FReasonDB%2Fmain%2Fdeploy%2Fazure%2Fazuredeploy.json";

    let docker = esc(r#"docker run --rm --pull always --name reasondb \
  -p 4444:4444 -p 5173:5173 \
  -v reasondb_data:/data \
  -e REASONDB_HOST=0.0.0.0 \
  brainfishai/reasondb:latest"#);

    let compose = esc(r#"services:
  node1:
    image: brainfishai/reasondb:latest
    environment:
      REASONDB_CLUSTER_ENABLED: "true"
      REASONDB_NODE_ID: node-1
      REASONDB_CLUSTER_NAME: reasondb-cluster
      REASONDB_HOST: node1
      REASONDB_PORT: "4444"
      REASONDB_RAFT_ADDR: node1:4445
      REASONDB_PATH: /data/reasondb.redb
    ports:
      - "4444:4444"
      - "4445:4445"
    volumes:
      - node1-data:/data
  node2:
    image: brainfishai/reasondb:latest
    environment:
      REASONDB_CLUSTER_ENABLED: "true"
      REASONDB_NODE_ID: node-2
      REASONDB_CLUSTER_NAME: reasondb-cluster
      REASONDB_HOST: node2
      REASONDB_PORT: "4444"
      REASONDB_RAFT_ADDR: node2:4445
      REASONDB_CLUSTER_MEMBERS: node-1@node1:4445
      REASONDB_PATH: /data/reasondb.redb
    ports:
      - "4446:4444"
    volumes:
      - node2-data:/data
    depends_on: [node1]
  node3:
    image: brainfishai/reasondb:latest
    environment:
      REASONDB_CLUSTER_ENABLED: "true"
      REASONDB_NODE_ID: node-3
      REASONDB_CLUSTER_NAME: reasondb-cluster
      REASONDB_HOST: node3
      REASONDB_PORT: "4444"
      REASONDB_RAFT_ADDR: node3:4445
      REASONDB_CLUSTER_MEMBERS: node-1@node1:4445,node-2@node2:4445
      REASONDB_PATH: /data/reasondb.redb
    ports:
      - "4447:4444"
    volumes:
      - node3-data:/data
    depends_on: [node1, node2]
  console:
    image: brainfishai/reasondb:latest
    command: ["reasondb-webui"]
    environment:
      REASONDB_UI_HOST: "0.0.0.0"
      REASONDB_UI_PORT: "5173"
      REASONDB_URL: http://node1:4444
    ports:
      - "5173:5173"
    depends_on: [node1]
volumes:
  node1-data:
  node2-data:
  node3-data:"#);

    let cli = esc(r#"# API
cargo run -p reasondb-server -- --host 0.0.0.0 --port 4444

# Cluster Console
cargo run -p reasondb-webui -- --host 0.0.0.0 --port 5173 --api-url http://127.0.0.1:4444"#);

    let body = format!(
        r#"
        <h1 class="page-title">Deploy to Cloud</h1>
        <p class="page-sub">One-click templates for AWS, Google Cloud, and Azure using <span class="mono">brainfishai/reasondb:latest</span>.</p>

        <div class="deploy-grid">
          <div class="card deploy-card">
            <div class="deploy-logo">
              <img src="/static/logo-aws.svg" alt="Amazon Web Services" width="120" height="72" />
            </div>
            <h3>AWS</h3>
            <p class="meta">CloudFormation — standalone or 3-node cluster</p>
            <p><a class="btn" href="{aws}" target="_blank" rel="noopener">Launch stack</a></p>
          </div>
          <div class="card deploy-card">
            <div class="deploy-logo">
              <img src="/static/logo-gcp.svg" alt="Google Cloud" width="96" height="78" />
            </div>
            <h3>Google Cloud</h3>
            <p class="meta">Cloud Run button — single service on <span class="mono">$PORT</span></p>
            <p><a class="btn" href="{gcp}" target="_blank" rel="noopener">Deploy to Cloud Run</a></p>
          </div>
          <div class="card deploy-card">
            <div class="deploy-logo">
              <img src="/static/logo-azure.svg" alt="Microsoft Azure" width="72" height="68" />
            </div>
            <h3>Azure</h3>
            <p class="meta">ARM / Bicep — Container Instances + Azure Files</p>
            <p><a class="btn" href="{azure}" target="_blank" rel="noopener">Deploy to Azure</a></p>
          </div>
        </div>

        <div class="card">
          <div class="card-head"><h3>Docker (standalone)</h3>
            <button type="button" class="btn secondary btn-sm" data-copy="docker-snippet">Copy</button>
          </div>
          <pre id="docker-snippet" class="code-block">{docker}</pre>
        </div>

        <div class="card">
          <div class="card-head"><h3>Docker Compose (3-node cluster + console)</h3>
            <button type="button" class="btn secondary btn-sm" data-copy="compose-snippet">Copy</button>
          </div>
          <pre id="compose-snippet" class="code-block">{compose}</pre>
        </div>

        <div class="card">
          <div class="card-head"><h3>Local CLI</h3>
            <button type="button" class="btn secondary btn-sm" data-copy="cli-snippet">Copy</button>
          </div>
          <pre id="cli-snippet" class="code-block">{cli}</pre>
        </div>

        <script>
          document.querySelectorAll('[data-copy]').forEach(function (btn) {{
            btn.addEventListener('click', function () {{
              var el = document.getElementById(btn.getAttribute('data-copy'));
              if (!el) return;
              navigator.clipboard.writeText(el.textContent).then(function () {{
                var prev = btn.textContent;
                btn.textContent = 'Copied';
                setTimeout(function () {{ btn.textContent = prev; }}, 1200);
              }});
            }});
          }});
        </script>
        "#,
        aws = esc(aws),
        gcp = esc(gcp),
        azure = esc(azure),
    );
    layout("Deploy", "deploy", conn, health, &body)
}

pub fn connect_page(
    conn: &ConnectionConfig,
    health: Option<&HealthResponse>,
    flash: Option<&str>,
) -> String {
    let flash_html = flash.map(flash_ok).unwrap_or_default();
    let key_placeholder = if conn.api_key.is_some() {
        "Configured (leave blank to keep)"
    } else {
        "Optional API key"
    };
    let body = format!(
        r#"
        <h1 class="page-title">Connect</h1>
        <p class="page-sub">Point this console at a ReasonDB API. Settings are stored in HttpOnly, SameSite=Strict cookies for this browser.</p>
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
                <input id="api_key" name="api_key" type="password" value="" placeholder="{key_placeholder}" autocomplete="off" />
                <label style="display:flex;gap:0.4rem;align-items:center;margin-top:0.35rem;font-weight:normal">
                  <input type="checkbox" name="clear_api_key" value="1" /> Clear stored API key
                </label>
              </div>
            </div>
            <p style="margin-top:1rem"><button class="btn" type="submit">Save &amp; test</button></p>
          </form>
        </div>
        "#,
        api_url = esc(&conn.api_url),
        key_placeholder = esc(key_placeholder),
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
        <p class="page-sub">Ingest a text/markdown document into a table (summaries off by default).</p>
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::HealthResponse;
    use crate::state::ConnectionConfig;

    fn sample_conn() -> ConnectionConfig {
        ConnectionConfig {
            api_url: "http://127.0.0.1:4444".into(),
            api_key: None,
        }
    }

    fn sample_health() -> HealthResponse {
        HealthResponse {
            status: "ok".into(),
            version: "0.5.10".into(),
            uptime_seconds: None,
        }
    }

    #[test]
    fn esc_escapes_html() {
        assert_eq!(esc(r#"a<b>&"c"#), "a&lt;b&gt;&amp;&quot;c");
    }

    #[test]
    fn layout_includes_sidebar_sections() {
        let html = layout(
            "T",
            "cluster",
            &sample_conn(),
            Some(&sample_health()),
            "<p>x</p>",
        );
        assert!(html.contains("Cluster Console"));
        assert!(html.contains("href=\"/cluster\""));
        assert!(html.contains("href=\"/deploy\""));
        assert!(html.contains("href=\"/backups\""));
        assert!(html.contains("class=\"active\""));
    }

    #[test]
    fn deploy_page_has_cloud_links() {
        let html = deploy_page(&sample_conn(), None);
        assert!(html.contains("cloudformation"));
        assert!(html.contains("deploy.cloud.run"));
        assert!(html.contains("portal.azure.com"));
        assert!(html.contains("brainfishai/reasondb:latest"));
        assert!(html.contains("/static/logo-aws.svg"));
        assert!(html.contains("/static/logo-gcp.svg"));
        assert!(html.contains("/static/logo-azure.svg"));
    }

    #[test]
    fn cluster_page_standalone_notice() {
        let status = ClusterStatusResponse {
            enabled: false,
            node_id: None,
            role: None,
            term: None,
            leader_id: None,
            node_count: 1,
            last_applied: None,
            commit_index: None,
            has_quorum: true,
            cluster_name: "standalone".into(),
        };
        let html = cluster_page(&sample_conn(), None, Some(&status), &[], None, None);
        assert!(html.contains("standalone"));
        assert!(html.contains("Clustering is disabled"));
    }
}
