//! Thin ReasonDB REST client used by the web UI (server-side).

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::state::ConnectionConfig;

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("request failed: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("API error ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("invalid response: {0}")]
    Invalid(String),
}

impl ApiError {
    pub fn user_message(&self) -> String {
        match self {
            Self::Transport(e) => format!("Could not reach ReasonDB: {e}"),
            Self::Api { status, message } => format!("HTTP {status}: {message}"),
            Self::Invalid(m) => m.clone(),
        }
    }
}

#[derive(Clone)]
pub struct ReasonDbApi {
    client: reqwest::Client,
    config: ConnectionConfig,
}

impl ReasonDbApi {
    pub fn new(config: ConnectionConfig) -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(120))
                .build()
                .expect("reqwest client"),
            config,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.config.api_url, path)
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(key) = &self.config.api_key {
            req.header("X-API-Key", key)
        } else {
            req
        }
    }

    async fn parse_json<T: for<'de> Deserialize<'de>>(
        &self,
        response: reqwest::Response,
    ) -> Result<T, ApiError> {
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            let message = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| {
                    v.get("message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                        .or_else(|| {
                            v.get("error").and_then(|e| match e {
                                Value::String(s) => Some(s.clone()),
                                Value::Object(o) => o
                                    .get("message")
                                    .and_then(|m| m.as_str())
                                    .map(str::to_string),
                                _ => None,
                            })
                        })
                })
                .unwrap_or_else(|| {
                    if body.is_empty() {
                        status
                            .canonical_reason()
                            .unwrap_or("request failed")
                            .to_string()
                    } else {
                        body.chars().take(300).collect()
                    }
                });
            return Err(ApiError::Api {
                status: status.as_u16(),
                message,
            });
        }
        serde_json::from_str(&body).map_err(|e| ApiError::Invalid(format!("{e}: {body}")))
    }

    // ── Health ──────────────────────────────────────────────────────────

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/health")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    // ── Tables ──────────────────────────────────────────────────────────

    pub async fn list_tables(&self) -> Result<ListTablesResponse, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/tables")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn get_table(&self, table_id: &str) -> Result<TableResponse, ApiError> {
        let path = format!("/v1/tables/{}", urlencoding(table_id));
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn create_table(
        &self,
        name: &str,
        description: Option<&str>,
    ) -> Result<TableResponse, ApiError> {
        let body = CreateTableRequest {
            name: name.to_string(),
            description: description
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        };
        let req = self
            .apply_auth(self.client.post(self.url("/v1/tables")))
            .json(&body);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn get_table_documents(
        &self,
        table_id: &str,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> Result<TableDocumentsResponse, ApiError> {
        let mut path = format!("/v1/tables/{}/documents", urlencoding(table_id));
        let mut qs = Vec::new();
        if let Some(l) = limit {
            qs.push(format!("limit={l}"));
        }
        if let Some(o) = offset {
            qs.push(format!("offset={o}"));
        }
        if !qs.is_empty() {
            path.push('?');
            path.push_str(&qs.join("&"));
        }
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    // ── Documents ───────────────────────────────────────────────────────

    pub async fn get_document(&self, document_id: &str) -> Result<DocumentDetail, ApiError> {
        let path = format!("/v1/documents/{}", urlencoding(document_id));
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn get_document_nodes(
        &self,
        document_id: &str,
    ) -> Result<Vec<NodeSummary>, ApiError> {
        let path = format!("/v1/documents/{}/nodes", urlencoding(document_id));
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn get_document_tree(&self, document_id: &str) -> Result<TreeNode, ApiError> {
        let path = format!("/v1/documents/{}/tree", urlencoding(document_id));
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    // ── Ingest / Jobs ───────────────────────────────────────────────────

    pub async fn ingest_text(
        &self,
        table_name: &str,
        request: &IngestTextRequest,
    ) -> Result<JobStatusResponse, ApiError> {
        let path = format!("/v1/tables/{}/ingest/text", urlencoding(table_name));
        let req = self
            .apply_auth(self.client.post(self.url(&path)))
            .json(request);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn get_job(&self, job_id: &str) -> Result<JobStatusResponse, ApiError> {
        let path = format!("/v1/jobs/{}", urlencoding(job_id));
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn list_jobs(
        &self,
        limit: Option<usize>,
    ) -> Result<Vec<JobStatusResponse>, ApiError> {
        let path = match limit {
            Some(n) => format!("/v1/jobs?limit={n}"),
            None => "/v1/jobs".to_string(),
        };
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    // ── Query ───────────────────────────────────────────────────────────

    pub async fn execute_query(&self, query: &str) -> Result<QueryServerResponse, ApiError> {
        let clean = query.trim().trim_end_matches(';').trim();
        let body = QueryRequest {
            query: clean.to_string(),
        };
        let req = self
            .apply_auth(self.client.post(self.url("/v1/query")))
            .json(&body);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    // ── Cluster ─────────────────────────────────────────────────────────

    pub async fn cluster_status(&self) -> Result<ClusterStatusResponse, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/cluster/status")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn cluster_nodes(&self) -> Result<ListNodesResponse, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/cluster/nodes")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn cluster_health(&self) -> Result<ClusterHealthResponse, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/cluster/health")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn add_cluster_node(
        &self,
        node_id: &str,
        raft_addr: &str,
        api_addr: Option<&str>,
    ) -> Result<OperationResponse, ApiError> {
        let body = AddNodeRequest {
            node_id: node_id.to_string(),
            raft_addr: raft_addr.to_string(),
            api_addr: api_addr
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        };
        let req = self
            .apply_auth(self.client.post(self.url("/v1/cluster/nodes/add")))
            .json(&body);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn remove_cluster_node(&self, node_id: &str) -> Result<OperationResponse, ApiError> {
        let body = RemoveNodeRequest {
            node_id: node_id.to_string(),
        };
        let req = self
            .apply_auth(self.client.post(self.url("/v1/cluster/nodes/remove")))
            .json(&body);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    // ── Backups ─────────────────────────────────────────────────────────

    pub async fn list_backups(&self) -> Result<Vec<BackupResponse>, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/backup")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn create_backup(
        &self,
        backup_type: &str,
        description: Option<&str>,
        verify: bool,
    ) -> Result<BackupResponse, ApiError> {
        let body = CreateBackupRequest {
            backup_type: backup_type.to_string(),
            description: description
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            verify,
        };
        let req = self
            .apply_auth(self.client.post(self.url("/v1/backup")))
            .json(&body);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn get_backup(&self, id: &str) -> Result<BackupResponse, ApiError> {
        let path = format!("/v1/backup/{}", urlencoding(id));
        let req = self.apply_auth(self.client.get(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn verify_backup(&self, id: &str) -> Result<BackupVerifyResponse, ApiError> {
        let path = format!("/v1/backup/{}/verify", urlencoding(id));
        let req = self.apply_auth(self.client.post(self.url(&path)));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn restore_backup(
        &self,
        id: &str,
        target_path: &str,
        overwrite: bool,
    ) -> Result<BackupRestoreResponse, ApiError> {
        let path = format!("/v1/backup/{}/restore", urlencoding(id));
        let body = RestoreRequest {
            target_path: target_path.to_string(),
            overwrite,
        };
        let req = self
            .apply_auth(self.client.post(self.url(&path)))
            .json(&body);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn delete_backup(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/v1/backup/{}", urlencoding(id));
        let req = self.apply_auth(self.client.delete(self.url(&path)));
        let response = req.send().await?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            // Reuse JSON error parsing; map success-shaped parse to a generic failure.
            match self.parse_json::<Value>(response).await {
                Err(e) => Err(e),
                Ok(_) => Err(ApiError::Api {
                    status: status.as_u16(),
                    message: "delete failed".into(),
                }),
            }
        }
    }

    // ── Auth keys ───────────────────────────────────────────────────────

    pub async fn list_api_keys(&self) -> Result<ListKeysResponse, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/auth/keys")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn create_api_key(
        &self,
        request: &CreateKeyRequest,
    ) -> Result<CreateKeyResponse, ApiError> {
        let req = self
            .apply_auth(self.client.post(self.url("/v1/auth/keys")))
            .json(request);
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn revoke_api_key(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/v1/auth/keys/{}", urlencoding(id));
        let req = self.apply_auth(self.client.delete(self.url(&path)));
        let response = req.send().await?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            match self.parse_json::<Value>(response).await {
                Err(e) => Err(e),
                Ok(_) => Err(ApiError::Api {
                    status: status.as_u16(),
                    message: "revoke failed".into(),
                }),
            }
        }
    }

    // ── Metrics / config / plugins ──────────────────────────────────────

    pub async fn metrics_text(&self) -> Result<String, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/metrics")));
        let response = req.send().await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            return Err(ApiError::Api {
                status: status.as_u16(),
                message: body.chars().take(300).collect(),
            });
        }
        Ok(body)
    }

    pub async fn get_llm_config(&self) -> Result<Value, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/config/llm")));
        let response = req.send().await?;
        self.parse_json(response).await
    }

    pub async fn list_plugins(&self) -> Result<PluginListResponse, ApiError> {
        let req = self.apply_auth(self.client.get(self.url("/v1/plugins")));
        let response = req.send().await?;
        self.parse_json(response).await
    }
}

fn urlencoding(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

// ── Response / request types (subset of OpenAPI) ────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    #[serde(default)]
    pub uptime_seconds: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableSummary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub document_count: u64,
    #[serde(default)]
    pub total_nodes: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListTablesResponse {
    #[serde(default)]
    pub tables: Vec<TableSummary>,
    #[serde(default)]
    pub total: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableResponse {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub document_count: u64,
    #[serde(default)]
    pub total_nodes: u64,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreateTableRequest {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableDocumentSummary {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub total_nodes: u64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableDocumentsResponse {
    pub table_id: String,
    #[serde(default)]
    pub documents: Vec<TableDocumentSummary>,
    #[serde(default)]
    pub total: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DocumentDetail {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub root_node_id: Option<String>,
    #[serde(default)]
    pub total_nodes: u64,
    #[serde(default)]
    pub max_depth: u64,
    #[serde(default)]
    pub source_path: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeSummary {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub depth: u32,
    #[serde(default)]
    pub is_leaf: bool,
    #[serde(default)]
    pub children_count: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TreeNode {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub depth: u32,
    #[serde(default)]
    pub is_leaf: bool,
    #[serde(default)]
    pub children: Vec<TreeNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IngestTextRequest {
    pub title: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generate_summaries: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_strategy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IngestStats {
    #[serde(default)]
    pub chars_extracted: u64,
    #[serde(default)]
    pub chunks_created: u64,
    #[serde(default)]
    pub nodes_created: u64,
    #[serde(default)]
    pub summaries_generated: u64,
    #[serde(default)]
    pub total_time_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IngestResponse {
    pub document_id: String,
    pub title: String,
    #[serde(default)]
    pub total_nodes: u64,
    #[serde(default)]
    pub max_depth: u64,
    #[serde(default)]
    pub stats: Option<IngestStats>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JobStatusResponse {
    pub job_id: String,
    pub status: String,
    #[serde(default)]
    pub progress: Option<String>,
    #[serde(default)]
    pub result: Option<IngestResponse>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct QueryRequest {
    query: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MatchedNodeResponse {
    #[serde(default)]
    pub node_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QueryDocument {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub table_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub total_nodes: Option<u64>,
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub highlights: Option<Vec<String>>,
    #[serde(default)]
    pub matched_nodes: Option<Vec<MatchedNodeResponse>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QueryAggregate {
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QueryServerResponse {
    #[serde(default)]
    pub documents: Vec<QueryDocument>,
    #[serde(default)]
    pub total_count: u64,
    #[serde(default)]
    pub execution_time_ms: u64,
    #[serde(default)]
    pub trace_id: Option<String>,
    #[serde(default)]
    pub aggregates: Option<Vec<QueryAggregate>>,
}

// ── Cluster ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct ClusterStatusResponse {
    pub enabled: bool,
    #[serde(default)]
    pub node_id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub term: Option<u64>,
    #[serde(default)]
    pub leader_id: Option<String>,
    #[serde(default)]
    pub node_count: usize,
    #[serde(default)]
    pub last_applied: Option<u64>,
    #[serde(default)]
    pub commit_index: Option<u64>,
    #[serde(default)]
    pub has_quorum: bool,
    #[serde(default)]
    pub cluster_name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub api_addr: String,
    #[serde(default)]
    pub raft_addr: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub is_leader: bool,
    #[serde(default)]
    pub can_serve_reads: bool,
    #[serde(default)]
    pub last_heartbeat: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListNodesResponse {
    #[serde(default)]
    pub nodes: Vec<NodeInfo>,
    #[serde(default)]
    pub count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClusterHealthResponse {
    pub healthy: bool,
    pub has_quorum: bool,
    pub has_leader: bool,
    #[serde(default)]
    pub node_count: usize,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OperationResponse {
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Serialize)]
struct AddNodeRequest {
    node_id: String,
    raft_addr: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_addr: Option<String>,
}

#[derive(Debug, Serialize)]
struct RemoveNodeRequest {
    node_id: String,
}

// ── Backup ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct BackupResponse {
    pub id: String,
    #[serde(default)]
    pub backup_type: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub table_count: usize,
    #[serde(default)]
    pub document_count: usize,
    #[serde(default)]
    pub node_count: usize,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreateBackupRequest {
    backup_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    verify: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackupVerifyResponse {
    pub backup_id: String,
    pub valid: bool,
}

#[derive(Debug, Serialize)]
struct RestoreRequest {
    target_path: String,
    overwrite: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackupRestoreResponse {
    pub status: String,
    pub backup_id: String,
    pub target_path: String,
}

// ── Auth ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct ApiKeyInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub key_prefix_hint: String,
    #[serde(default)]
    pub environment: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub rate_limit_rpm: Option<u32>,
    #[serde(default)]
    pub rate_limit_rpd: Option<u32>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub last_used_at: Option<i64>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub usage_count: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListKeysResponse {
    #[serde(default)]
    pub keys: Vec<ApiKeyInfo>,
    #[serde(default)]
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateKeyRequest {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_limit_rpm: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_limit_rpd: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in_days: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateKeyResponse {
    pub id: String,
    pub key: String,
    #[serde(default)]
    pub key_prefix_hint: String,
    pub name: String,
    #[serde(default)]
    pub environment: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub warning: String,
}

// ── Plugins ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct PluginInfo {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub formats: Vec<String>,
    #[serde(default)]
    pub handles_urls: bool,
    #[serde(default)]
    pub priority: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PluginListResponse {
    #[serde(default)]
    pub plugins: Vec<PluginInfo>,
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cluster_status_deserializes_standalone() {
        let json = r#"{
            "enabled": false,
            "node_id": null,
            "role": null,
            "term": null,
            "leader_id": null,
            "node_count": 1,
            "last_applied": null,
            "commit_index": null,
            "has_quorum": true,
            "cluster_name": "standalone"
        }"#;
        let s: ClusterStatusResponse = serde_json::from_str(json).unwrap();
        assert!(!s.enabled);
        assert_eq!(s.cluster_name, "standalone");
        assert!(s.has_quorum);
    }

    #[test]
    fn node_info_deserializes() {
        let json = r#"{
            "id": "node-1",
            "name": "node-1",
            "api_addr": "127.0.0.1:4444",
            "raft_addr": "127.0.0.1:4445",
            "role": "Leader",
            "status": "healthy",
            "is_leader": true,
            "can_serve_reads": true,
            "last_heartbeat": 1700000000
        }"#;
        let n: NodeInfo = serde_json::from_str(json).unwrap();
        assert!(n.is_leader);
        assert_eq!(n.role, "Leader");
    }

    #[test]
    fn backup_response_deserializes() {
        let json = r#"{
            "id": "bak_1",
            "backup_type": "Full",
            "created_at": "2024-01-01T00:00:00Z",
            "table_count": 1,
            "document_count": 2,
            "node_count": 3,
            "size_bytes": 100,
            "description": null
        }"#;
        let b: BackupResponse = serde_json::from_str(json).unwrap();
        assert_eq!(b.id, "bak_1");
        assert_eq!(b.size_bytes, 100);
    }

    #[test]
    fn job_status_deserializes_queued() {
        let json = r#"{
            "job_id": "job_1",
            "status": "queued",
            "created_at": "2024-01-01T00:00:00Z",
            "updated_at": "2024-01-01T00:00:00Z"
        }"#;
        let j: JobStatusResponse = serde_json::from_str(json).unwrap();
        assert_eq!(j.status, "queued");
    }

    #[test]
    fn create_key_request_serializes() {
        let req = CreateKeyRequest {
            name: "ops".into(),
            environment: Some("test".into()),
            permissions: Some(vec!["read".into(), "admin".into()]),
            description: None,
            rate_limit_rpm: None,
            rate_limit_rpd: None,
            expires_in_days: Some(30),
        };
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(v["name"], "ops");
        assert_eq!(v["expires_in_days"], 30);
        assert!(v.get("description").is_none());
    }
}
