//! Storage engine for ReasonDB
//!
//! This module provides persistent storage using redb, a fast embedded database.
//! It provides CRUD operations for tables, documents, nodes, and relationships,
//! with secondary indexes for fast filtering.
//!
//! Serialization formats per table:
//! - `nodes`, `documents` — MessagePack (rmp-serde), with bincode/V1 fallback for legacy records
//! - `tables`, `traces`, `rate_limits` — JSON, with bincode fallback for legacy records
//!
//! # Module Structure
//!
//! - `tables` - Table CRUD operations
//! - `documents` - Document CRUD operations
//! - `nodes` - Node CRUD operations
//! - `indexes` - Secondary index management
//! - `queries` - Search and filter operations
//! - `relations` - Document relationship operations

mod config;
mod documents;
mod indexes;
mod jobs;
pub mod migration;
mod nodes;
mod queries;
pub mod rate_limits;
mod relations;
mod tables;
mod traces;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use redb::{Database, MultimapTableDefinition, ReadableDatabase, TableDefinition};
use tracing::warn;

use crate::error::{ReasonError, Result, StorageError};

/// Open or create a redb database, upgrading on-disk file format v2 → v3 when needed.
///
/// ReasonDB previously used redb 2.x, which wrote **file format v2**. redb 3+/5 only
/// open **file format v3**. Existing databases are migrated in-place via the redb 2.6
/// bridge (`Database::upgrade()`), which is idempotent.
///
/// Value encodings used by ReasonDB (`&str` / `&[u8]` payloads) are unchanged in redb 5;
/// only the file envelope is rewritten. App-level record migrations (bincode → MessagePack)
/// remain separate in [`migration`].
pub fn open_database<P: AsRef<Path>>(path: P) -> Result<Database> {
    let path = path.as_ref();
    match Database::create(path) {
        Ok(db) => Ok(db),
        Err(redb::DatabaseError::UpgradeRequired(version)) => {
            warn!(
                path = %path.display(),
                from_version = version,
                "redb file format upgrade required (v2 → v3); upgrading in place"
            );
            upgrade_database_file_format(path)?;
            Database::create(path).map_err(|e| {
                ReasonError::Storage(StorageError::OpenError(format!(
                    "Failed to open database at {} after file-format upgrade: {e}",
                    path.display()
                )))
            })
        }
        Err(e) => Err(ReasonError::Storage(StorageError::from(e))),
    }
}

/// Migrate an existing redb v2 database file to v3 using the redb 2.6 bridge.
fn upgrade_database_file_format(path: &Path) -> Result<()> {
    let path_buf = PathBuf::from(path);
    let mut db = redb_v2::Database::open(&path_buf).map_err(|e| {
        ReasonError::Storage(StorageError::OpenError(format!(
            "Failed to open redb v2 database at {} for upgrade: {e}. \
             Ensure no other ReasonDB process has the file open, then retry. \
             If this keeps failing, restore from a backup and re-import.",
            path.display()
        )))
    })?;
    db.upgrade().map_err(|e| {
        ReasonError::Storage(StorageError::OpenError(format!(
            "Failed to upgrade redb database at {} from file format v2 to v3: {e}. \
             The file may be damaged; restore from a backup.",
            path.display()
        )))
    })?;
    // Drop the 2.6 handle so the file lock is released before redb 5 reopens.
    drop(db);
    Ok(())
}

// ==================== Table Definitions ====================

/// Primary table for nodes (NodeId -> MessagePack bytes)
pub(crate) const NODES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("nodes");

/// Primary table for documents (DocumentId -> MessagePack bytes)
pub(crate) const DOCUMENTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("documents");

/// Primary table for tables (TableId -> JSON bytes)
pub(crate) const TABLES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("tables");

/// Document-to-nodes index (DocumentId -> node IDs as JSON)
pub(crate) const DOC_NODES_INDEX: TableDefinition<&str, &[u8]> =
    TableDefinition::new("doc_nodes_index");

/// Table-to-documents index (TableId -> DocumentIds)
pub(crate) const IDX_TABLE_DOCS: MultimapTableDefinition<&str, &str> =
    MultimapTableDefinition::new("idx_table_docs");

/// Tag-to-documents index (Tag -> DocumentIds)
pub(crate) const IDX_TAG_DOCS: MultimapTableDefinition<&str, &str> =
    MultimapTableDefinition::new("idx_tag_docs");

/// Metadata value index (field:value -> DocumentIds)
pub(crate) const IDX_METADATA: MultimapTableDefinition<&str, &str> =
    MultimapTableDefinition::new("idx_metadata");

/// Table slug-to-ID index (slug -> TableId) for unique name enforcement
pub(crate) const IDX_TABLE_SLUG: TableDefinition<&str, &str> =
    TableDefinition::new("idx_table_slug");

/// Primary table for ingestion jobs (JobId -> raw bytes, caller-managed encoding)
pub(crate) const JOBS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("jobs");

/// Job ordering index (timestamp_jobId -> JobId) for FIFO ordering
pub(crate) const JOBS_ORDER_TABLE: TableDefinition<&str, &str> = TableDefinition::new("jobs_order");

/// Rate limit snapshots (ClientId -> JSON bytes) for persistence across restarts
pub(crate) const RATE_LIMITS_TABLE: TableDefinition<&str, &[u8]> =
    TableDefinition::new("rate_limits");

/// Query traces (TraceId -> JSON bytes) for audit and observability
pub(crate) const TRACES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("traces");

// ==================== NodeStore ====================

/// Storage engine for ReasonDB.
///
/// Provides persistent storage for `Table`, `Document`, and `PageNode` objects using redb.
/// Tables and traces are encoded as JSON; nodes and documents use MessagePack.
/// Includes secondary indexes for fast filtered queries.
///
/// # Example
///
/// ```rust,no_run
/// use reasondb_core::{NodeStore, PageNode, Document, Table, SearchFilter};
///
/// # fn main() -> anyhow::Result<()> {
/// let store = NodeStore::open("./my_database")?;
///
/// // Create a table first (required for documents)
/// let table = Table::new("Legal".to_string());
/// store.insert_table(&table)?;
///
/// // Insert a document in the table
/// let mut doc = Document::new("Contract".to_string(), &table.id);
/// doc.tags = vec!["nda".to_string()];
/// store.insert_document(&doc)?;
///
/// // Filter documents
/// let filter = SearchFilter::new().with_table_id(&table.id);
/// let docs = store.find_documents(&filter)?;
/// # Ok(())
/// # }
/// ```
pub struct NodeStore {
    pub(crate) db: Arc<Database>,
}

impl NodeStore {
    /// Open or create a database at the given path.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the database file
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot be opened or created.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let db = open_database(path)?;
        Self::initialize_tables(&db)?;
        Ok(Self { db: Arc::new(db) })
    }

    /// Create a NodeStore from an existing database instance.
    ///
    /// This is useful when sharing a database between multiple components.
    ///
    /// # Arguments
    ///
    /// * `db` - An existing Arc<Database> instance
    ///
    /// # Errors
    ///
    /// Returns an error if the tables cannot be initialized.
    pub fn from_db(db: Arc<Database>) -> Result<Self> {
        Self::initialize_tables(&db)?;
        Ok(Self { db })
    }

    /// Get a reference to the underlying database Arc.
    ///
    /// This can be used to share the database with other components.
    pub fn database(&self) -> Arc<Database> {
        Arc::clone(&self.db)
    }

    /// Initialize all database tables.
    fn initialize_tables(db: &Database) -> Result<()> {
        let write_txn = db.begin_write().map_err(StorageError::from)?;
        {
            // Primary tables
            let _ = write_txn
                .open_table(NODES_TABLE)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_table(DOCUMENTS_TABLE)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_table(TABLES_TABLE)
                .map_err(StorageError::from)?;

            // Index tables
            let _ = write_txn
                .open_table(DOC_NODES_INDEX)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_multimap_table(IDX_TABLE_DOCS)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_multimap_table(IDX_TAG_DOCS)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_multimap_table(IDX_METADATA)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_table(IDX_TABLE_SLUG)
                .map_err(StorageError::from)?;

            // Job tables
            let _ = write_txn
                .open_table(JOBS_TABLE)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_table(JOBS_ORDER_TABLE)
                .map_err(StorageError::from)?;

            // Rate limit snapshot table
            let _ = write_txn
                .open_table(RATE_LIMITS_TABLE)
                .map_err(StorageError::from)?;

            // Query trace table
            let _ = write_txn
                .open_table(TRACES_TABLE)
                .map_err(StorageError::from)?;

            // Config table
            let _ = write_txn
                .open_table(config::CONFIG_TABLE)
                .map_err(StorageError::from)?;

            // Relation tables
            let _ = write_txn
                .open_table(relations::RELATIONS)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_multimap_table(relations::IDX_FROM_DOC)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_multimap_table(relations::IDX_TO_DOC)
                .map_err(StorageError::from)?;
            let _ = write_txn
                .open_table(relations::IDX_DOC_PAIR)
                .map_err(StorageError::from)?;
        }
        write_txn.commit().map_err(StorageError::from)?;
        Ok(())
    }

    /// Get database statistics.
    pub fn stats(&self) -> Result<StoreStats> {
        let read_txn = self.db.begin_read().map_err(StorageError::from)?;
        let nodes_table = read_txn
            .open_table(NODES_TABLE)
            .map_err(StorageError::from)?;
        let docs_table = read_txn
            .open_table(DOCUMENTS_TABLE)
            .map_err(StorageError::from)?;
        let tables_table = read_txn
            .open_table(TABLES_TABLE)
            .map_err(StorageError::from)?;

        use redb::ReadableTableMetadata;
        Ok(StoreStats {
            total_nodes: nodes_table
                .len()
                .map_err(|e| StorageError::TableError(e.to_string()))?
                as usize,
            total_documents: docs_table
                .len()
                .map_err(|e| StorageError::TableError(e.to_string()))?
                as usize,
            total_tables: tables_table
                .len()
                .map_err(|e| StorageError::TableError(e.to_string()))?
                as usize,
        })
    }
}

/// Database statistics
#[derive(Debug, Clone)]
pub struct StoreStats {
    pub total_nodes: usize,
    pub total_documents: usize,
    pub total_tables: usize,
}

#[cfg(test)]
mod open_database_tests {
    use super::open_database;
    use redb::{ReadableDatabase, ReadableTable};
    use tempfile::tempdir;

    /// Create a v2-format DB with redb 2.6, then open it via redb 5's upgrade path.
    #[test]
    fn upgrades_v2_file_format_in_place() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("legacy-v2.redb");

        // redb 2.6 creates file format v2 by default.
        {
            let db = redb_v2::Database::create(&path).expect("create v2 db");
            let txn = db.begin_write().unwrap();
            {
                let mut table = txn
                    .open_table(redb_v2::TableDefinition::<&str, &[u8]>::new("nodes"))
                    .unwrap();
                table.insert("k", b"v".as_slice()).unwrap();
            }
            txn.commit().unwrap();
        }

        // open_database should detect UpgradeRequired, migrate via 2.6, then open with 5.x
        let db = open_database(&path).expect("upgrade + open");
        let txn = db.begin_read().unwrap();
        let table = txn
            .open_table(redb::TableDefinition::<&str, &[u8]>::new("nodes"))
            .unwrap();
        let guard = table
            .get("k")
            .unwrap()
            .expect("value present after upgrade");
        assert_eq!(guard.value(), b"v");
    }

    #[test]
    fn creates_fresh_v3_database() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("fresh.redb");
        let db = open_database(&path).expect("create");
        drop(db);
        // Re-open without upgrade path
        let _db = open_database(&path).expect("reopen");
    }
}
