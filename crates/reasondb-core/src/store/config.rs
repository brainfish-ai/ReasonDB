//! Database-backed configuration storage
//!
//! Stores LLM settings (and future config) in the same ReDB database
//! as documents and nodes. Uses JSON serialization for human-debuggability.

use redb::{ReadableDatabase, ReadableTable, TableDefinition};

use crate::error::{Result, StorageError};
use crate::llm::config::LlmSettings;

use super::NodeStore;

/// Key-value config table (config_key -> JSON bytes)
pub(crate) const CONFIG_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("config");

const LLM_SETTINGS_KEY: &str = "llm_settings";

impl NodeStore {
    /// Retrieve the persisted LLM settings, or `None` if never stored.
    /// Transparently decrypts `enc:v1:` API keys when `REASONDB_ENCRYPTION_KEY` is configured,
    /// while remaining readable for legacy plaintext records during migration.
    pub fn get_llm_settings(&self) -> Result<Option<LlmSettings>> {
        let cipher =
            crate::security::SecretCipher::from_env().map_err(StorageError::Deserialization)?;
        self.get_llm_settings_with_cipher(&cipher)
    }

    /// Retrieve persisted LLM settings using an explicit `SecretCipher`.
    pub fn get_llm_settings_with_cipher(
        &self,
        cipher: &crate::security::SecretCipher,
    ) -> Result<Option<LlmSettings>> {
        let read_txn = self.db.begin_read().map_err(StorageError::from)?;
        let table = read_txn
            .open_table(CONFIG_TABLE)
            .map_err(StorageError::from)?;

        let bytes = match table.get(LLM_SETTINGS_KEY) {
            Ok(Some(guard)) => Some(guard.value().to_vec()),
            Ok(None) => None,
            Err(e) => return Err(StorageError::TableError(e.to_string()).into()),
        };
        match bytes {
            Some(bytes) => {
                let mut settings: LlmSettings = serde_json::from_slice(&bytes)
                    .map_err(|e| StorageError::Deserialization(format!("LLM settings: {}", e)))?;
                if let Some(ref key) = settings.ingestion.api_key {
                    settings.ingestion.api_key = Some(
                        cipher
                            .decrypt_or_legacy(key)
                            .map_err(StorageError::Deserialization)?,
                    );
                }
                if let Some(ref key) = settings.retrieval.api_key {
                    settings.retrieval.api_key = Some(
                        cipher
                            .decrypt_or_legacy(key)
                            .map_err(StorageError::Deserialization)?,
                    );
                }
                Ok(Some(settings))
            }
            None => Ok(None),
        }
    }

    /// Persist LLM settings to the database.
    /// Encrypts API keys with AES-256-GCM when `REASONDB_ENCRYPTION_KEY` is configured.
    pub fn set_llm_settings(&self, settings: &LlmSettings) -> Result<()> {
        let cipher =
            crate::security::SecretCipher::from_env().map_err(StorageError::Serialization)?;
        self.set_llm_settings_with_cipher(settings, &cipher)
    }

    /// Persist LLM settings using an explicit `SecretCipher`.
    pub fn set_llm_settings_with_cipher(
        &self,
        settings: &LlmSettings,
        cipher: &crate::security::SecretCipher,
    ) -> Result<()> {
        let mut to_store = settings.clone();
        let has_key = to_store.ingestion.api_key.is_some() || to_store.retrieval.api_key.is_some();
        if has_key && !cipher.is_configured() {
            tracing::warn!(
                "{} is not set: persisting LLM API key to redb without envelope encryption. Set {} to a 32-byte base64 or 64-char hex key.",
                crate::security::ENCRYPTION_KEY_ENV,
                crate::security::ENCRYPTION_KEY_ENV
            );
        }
        if let Some(ref key) = to_store.ingestion.api_key {
            to_store.ingestion.api_key = Some(
                cipher
                    .encrypt_if_configured(key)
                    .map_err(StorageError::Serialization)?,
            );
        }
        if let Some(ref key) = to_store.retrieval.api_key {
            to_store.retrieval.api_key = Some(
                cipher
                    .encrypt_if_configured(key)
                    .map_err(StorageError::Serialization)?,
            );
        }

        let bytes = serde_json::to_vec(&to_store)
            .map_err(|e| StorageError::Serialization(format!("LLM settings: {}", e)))?;

        let write_txn = self.db.begin_write().map_err(StorageError::from)?;
        {
            let mut table = write_txn
                .open_table(CONFIG_TABLE)
                .map_err(StorageError::from)?;
            table
                .insert(LLM_SETTINGS_KEY, bytes.as_slice())
                .map_err(|e| StorageError::TableError(e.to_string()))?;
        }
        write_txn.commit().map_err(StorageError::from)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::config::{LlmModelConfig, LlmOptions};

    #[test]
    fn test_round_trip_llm_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let store = NodeStore::open(tmp.path().join("test.db")).unwrap();

        assert!(store.get_llm_settings().unwrap().is_none());

        let settings = LlmSettings {
            ingestion: LlmModelConfig {
                provider: "openai".into(),
                api_key: Some("sk-test".into()),
                model: Some("gpt-4o-mini".into()),
                base_url: None,
                region: None,
                options: LlmOptions {
                    temperature: Some(0.2),
                    disable_thinking: true,
                    ..Default::default()
                },
            },
            retrieval: LlmModelConfig {
                provider: "anthropic".into(),
                api_key: Some("sk-ant-test".into()),
                model: Some("claude-sonnet-4-5-20250929".into()),
                base_url: None,
                region: None,
                options: LlmOptions::default(),
            },
        };

        store.set_llm_settings(&settings).unwrap();
        let loaded = store.get_llm_settings().unwrap().unwrap();

        assert_eq!(loaded.ingestion.provider, "openai");
        assert_eq!(loaded.retrieval.provider, "anthropic");
        assert_eq!(loaded.ingestion.options.temperature, Some(0.2));
        assert!(loaded.ingestion.options.disable_thinking);
    }
}
