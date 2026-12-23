//! Security and post-quantum cryptography (PQC) primitives.
//!
//! Shared across `reasondb-core` and `reasondb-server`:
//! - `aws-lc-rs` rustls provider configured with `X25519MLKEM768` preferred
//!   and TLS 1.3 AES-256-GCM / ChaCha20-Poly1305 cipher suites only.
//! - Mutual TLS (mTLS) client/server builders for Raft inter-node RPC.
//! - Constant-time comparisons over fixed-length SHA-256 digests.
//! - Keyed HMAC-SHA-256 hashing for rate-limit bucket identifiers.
//! - AES-256-GCM envelope encryption for LLM API keys stored at rest.
//! - DNS-resolving SSRF URL validation and redirect policy enforcement.
//! - Upstream error redaction and URL normalization helpers.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use aws_lc_rs::hmac;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::engine::general_purpose::{STANDARD as BASE64_STD, URL_SAFE_NO_PAD as BASE64_URL};
use base64::Engine;
use regex::Regex;
use rustls::crypto::CryptoProvider;
use rustls::{CipherSuite, ClientConfig, NamedGroup, RootCertStore, ServerConfig};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tracing::{info, warn};
use url::Url;
use zeroize::Zeroizing;

/// Prefix for AES-256-GCM encrypted secrets stored in `redb`.
pub const ENCRYPTED_SECRET_PREFIX: &str = "enc:v1:";

/// Prefix for HMAC-SHA-256 hashed rate-limit bucket keys stored in `redb`.
pub const HMAC_KEY_PREFIX: &str = "hmac:";

/// Env var holding a 32-byte encryption key (base64 or 64-char hex) for LLM API keys at rest.
pub const ENCRYPTION_KEY_ENV: &str = "REASONDB_ENCRYPTION_KEY";

/// Env var holding an optional 32-byte HMAC key (base64 or 64-char hex) for rate-limit hashing.
pub const RATELIMIT_HMAC_KEY_ENV: &str = "REASONDB_RATELIMIT_HMAC_KEY";

/// Env var enabling private/loopback LLM base URLs (e.g. self-hosted Ollama/vLLM).
pub const ALLOW_PRIVATE_LLM_BASE_URLS_ENV: &str = "REASONDB_ALLOW_PRIVATE_LLM_BASE_URLS";

/// Install `aws-lc-rs` as the process-wide default `rustls` crypto provider.
/// Safe to call multiple times; subsequent calls are no-ops.
pub fn install_default_crypto_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// Build a PQ-hardened `rustls` `CryptoProvider` backed by `aws-lc-rs`:
/// - `X25519MLKEM768` is placed first in `kx_groups` so hybrid PQ key exchange
///   is negotiated whenever both peers support it.
/// - Cipher suites are restricted to TLS 1.3 AES-256-GCM and ChaCha20-Poly1305
///   (disabling AES-128-GCM and all TLS 1.2 suites).
pub fn pq_crypto_provider() -> Arc<CryptoProvider> {
    let mut provider = rustls::crypto::aws_lc_rs::default_provider();

    // Put X25519MLKEM768 first while keeping classical groups as fallback.
    let mut kx_groups = Vec::with_capacity(provider.kx_groups.len());
    if let Some(pos) = provider
        .kx_groups
        .iter()
        .position(|g| g.name() == NamedGroup::X25519MLKEM768)
    {
        kx_groups.push(provider.kx_groups.remove(pos));
    }
    kx_groups.extend(provider.kx_groups);
    provider.kx_groups = kx_groups;

    // Keep only 256-bit TLS 1.3 AEAD suites.
    provider.cipher_suites.retain(|suite| {
        matches!(
            suite.suite(),
            CipherSuite::TLS13_AES_256_GCM_SHA384 | CipherSuite::TLS13_CHACHA20_POLY1305_SHA256
        )
    });

    Arc::new(provider)
}

/// Load a PEM certificate chain from disk.
pub fn load_certs_pem(path: &Path) -> Result<Vec<CertificateDer<'static>>, String> {
    CertificateDer::pem_file_iter(path)
        .map_err(|e| {
            format!(
                "Failed to open certificate file '{}': {}",
                path.display(),
                e
            )
        })?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| {
            format!(
                "Failed to parse certificate PEM '{}': {}",
                path.display(),
                e
            )
        })
}

/// Load a PEM private key from disk.
pub fn load_private_key_pem(path: &Path) -> Result<PrivateKeyDer<'static>, String> {
    PrivateKeyDer::from_pem_file(path)
        .map_err(|e| format!("Failed to load private key '{}': {}", path.display(), e))
}

/// Build a PQ-hardened TLS 1.3 `ClientConfig` with optional custom CA and mTLS client identity.
pub fn build_pq_client_config(
    ca_pem_path: Option<&Path>,
    client_cert_pem: Option<&Path>,
    client_key_pem: Option<&Path>,
) -> Result<ClientConfig, String> {
    let mut roots = RootCertStore::empty();
    if let Some(ca_path) = ca_pem_path {
        let ca_certs = load_certs_pem(ca_path)?;
        if ca_certs.is_empty() {
            return Err(format!(
                "CA bundle '{}' contains no certificates",
                ca_path.display()
            ));
        }
        for cert in ca_certs {
            roots
                .add(cert)
                .map_err(|e| format!("Invalid CA certificate in '{}': {}", ca_path.display(), e))?;
        }
    } else {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }

    let builder = ClientConfig::builder_with_provider(pq_crypto_provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| format!("Failed to configure TLS 1.3 client: {}", e))?
        .with_root_certificates(roots);

    match (client_cert_pem, client_key_pem) {
        (Some(cert_path), Some(key_path)) => {
            let certs = load_certs_pem(cert_path)?;
            let key = load_private_key_pem(key_path)?;
            builder
                .with_client_auth_cert(certs, key)
                .map_err(|e| format!("Failed to configure mTLS client identity: {}", e))
        }
        (None, None) => Ok(builder.with_no_client_auth()),
        _ => Err("Both client cert and client key must be provided for mTLS".to_string()),
    }
}

/// Build a PQ-hardened TLS 1.3 `ServerConfig` with optional mutual TLS client verification.
pub fn build_pq_server_config(
    cert_pem: &Path,
    key_pem: &Path,
    client_ca_pem: Option<&Path>,
) -> Result<ServerConfig, String> {
    let certs = load_certs_pem(cert_pem)?;
    if certs.is_empty() {
        return Err(format!(
            "Certificate file '{}' is empty",
            cert_pem.display()
        ));
    }
    let key = load_private_key_pem(key_pem)?;

    let provider = pq_crypto_provider();
    let builder = ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| format!("Failed to configure TLS 1.3 server: {}", e))?;

    let config = if let Some(ca_path) = client_ca_pem {
        let mut client_roots = RootCertStore::empty();
        let ca_certs = load_certs_pem(ca_path)?;
        if ca_certs.is_empty() {
            return Err(format!("Client CA file '{}' is empty", ca_path.display()));
        }
        for cert in ca_certs {
            client_roots
                .add(cert)
                .map_err(|e| format!("Invalid client CA cert in '{}': {}", ca_path.display(), e))?;
        }
        let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
            Arc::new(client_roots),
            provider,
        )
        .build()
        .map_err(|e| format!("Failed to build mTLS client verifier: {}", e))?;
        builder
            .with_client_cert_verifier(verifier)
            .with_single_cert(certs, key)
            .map_err(|e| format!("Failed to configure mTLS server cert: {}", e))?
    } else {
        builder
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .map_err(|e| format!("Failed to configure TLS server cert: {}", e))?
    };

    Ok(config)
}

/// Constant-time equality over SHA-256 digests so neither length nor prefix leaks via timing.
pub fn constant_time_eq_sha256(a: &[u8], b: &[u8]) -> bool {
    let digest_a = Sha256::digest(a);
    let digest_b = Sha256::digest(b);
    bool::from(digest_a.as_slice().ct_eq(digest_b.as_slice()))
}

/// Constant-time string comparison using fixed-length SHA-256 digests.
pub fn constant_time_eq_str(a: &str, b: &str) -> bool {
    constant_time_eq_sha256(a.as_bytes(), b.as_bytes())
}

/// Parse a 32-byte key from hex (64 chars) or base64 (standard or URL-safe no-pad).
pub fn parse_32_byte_key(raw: &str) -> Result<Zeroizing<[u8; 32]>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Key must not be empty".to_string());
    }

    let bytes = if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        hex::decode(trimmed).map_err(|e| format!("Invalid hex key: {}", e))?
    } else if let Ok(decoded) = BASE64_STD.decode(trimmed) {
        decoded
    } else if let Ok(decoded) = BASE64_URL.decode(trimmed) {
        decoded
    } else {
        return Err("Key must be 32 bytes encoded as 64-char hex or base64".to_string());
    };

    if bytes.len() != 32 {
        return Err(format!("Expected 32-byte key, got {} bytes", bytes.len()));
    }

    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Keyed HMAC-SHA-256 hasher for rate-limit bucket identifiers so raw API keys
/// and master keys are never persisted or exposed in `redb`.
#[derive(Clone)]
pub struct KeyHasher {
    key: hmac::Key,
}

impl std::fmt::Debug for KeyHasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyHasher").finish_non_exhaustive()
    }
}

impl KeyHasher {
    /// Construct from an explicit 32-byte secret.
    pub fn from_secret(secret: &[u8; 32]) -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, secret),
        }
    }

    /// Load from `REASONDB_RATELIMIT_HMAC_KEY`, or generate an ephemeral random per-process key.
    pub fn from_env_or_ephemeral() -> Self {
        if let Ok(raw) = std::env::var(RATELIMIT_HMAC_KEY_ENV) {
            if !raw.trim().is_empty() {
                match parse_32_byte_key(&raw) {
                    Ok(secret) => return Self::from_secret(&secret),
                    Err(e) => {
                        warn!(
                            "Invalid {} ({}); falling back to ephemeral HMAC key",
                            RATELIMIT_HMAC_KEY_ENV, e
                        );
                    }
                }
            }
        }
        Self::ephemeral()
    }

    /// Generate a fresh ephemeral random 256-bit HMAC key for this process.
    pub fn ephemeral() -> Self {
        let rng = SystemRandom::new();
        let mut secret = Zeroizing::new([0u8; 32]);
        rng.fill(secret.as_mut())
            .expect("OS CSPRNG failed while generating HMAC key");
        Self::from_secret(&secret)
    }

    /// Hash a raw API key / master key into an opaque `hmac:<hex>` identifier.
    /// Already-hashed identifiers are returned unchanged to avoid double hashing.
    pub fn hash_key_id(&self, raw_key: &str) -> String {
        if raw_key.starts_with(HMAC_KEY_PREFIX) {
            return raw_key.to_string();
        }
        let tag = hmac::sign(&self.key, raw_key.as_bytes());
        format!("{}{}", HMAC_KEY_PREFIX, hex::encode(tag.as_ref()))
    }
}

/// Process-wide default `KeyHasher` initialized from env or CSPRNG.
pub fn global_key_hasher() -> &'static KeyHasher {
    static HASHER: OnceLock<KeyHasher> = OnceLock::new();
    HASHER.get_or_init(KeyHasher::from_env_or_ephemeral)
}

/// AES-256-GCM envelope cipher for encrypting LLM API keys stored in `redb`.
pub struct SecretCipher {
    key: Option<LessSafeKey>,
}

impl std::fmt::Debug for SecretCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretCipher")
            .field("configured", &self.key.is_some())
            .finish()
    }
}

impl SecretCipher {
    /// Create a cipher from an explicit 32-byte key.
    pub fn from_key_bytes(key_bytes: &[u8; 32]) -> Result<Self, String> {
        let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
            .map_err(|_| "Failed to initialize AES-256-GCM key".to_string())?;
        Ok(Self {
            key: Some(LessSafeKey::new(unbound)),
        })
    }

    /// Create an unconfigured (passthrough) cipher.
    pub fn disabled() -> Self {
        Self { key: None }
    }

    /// Load from `REASONDB_ENCRYPTION_KEY`. Returns an error if the env var is set
    /// to an invalid value; returns a disabled cipher if unset/empty.
    pub fn from_env() -> Result<Self, String> {
        match std::env::var(ENCRYPTION_KEY_ENV) {
            Ok(raw) if !raw.trim().is_empty() => {
                let key_bytes = parse_32_byte_key(&raw)?;
                Self::from_key_bytes(&key_bytes)
            }
            _ => Ok(Self::disabled()),
        }
    }

    /// Returns true if an encryption key is configured.
    pub fn is_configured(&self) -> bool {
        self.key.is_some()
    }

    /// Encrypt a secret value if a key is configured; otherwise return plaintext
    /// (and callers should log a warning when persisting plaintext to disk).
    pub fn encrypt_if_configured(&self, plaintext: &str) -> Result<String, String> {
        if plaintext.starts_with(ENCRYPTED_SECRET_PREFIX) {
            return Ok(plaintext.to_string());
        }
        let Some(ref key) = self.key else {
            return Ok(plaintext.to_string());
        };
        let rng = SystemRandom::new();
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rng.fill(&mut nonce_bytes)
            .map_err(|_| "OS CSPRNG failed while generating AES-GCM nonce".to_string())?;

        let nonce = Nonce::assume_unique_for_key(nonce_bytes);
        let mut in_out = plaintext.as_bytes().to_vec();
        key.seal_in_place_append_tag(nonce, Aad::from(b"reasondb:llm_api_key:v1"), &mut in_out)
            .map_err(|_| "AES-256-GCM encryption failed".to_string())?;

        let mut combined = Vec::with_capacity(NONCE_LEN + in_out.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&in_out);
        Ok(format!(
            "{}{}",
            ENCRYPTED_SECRET_PREFIX,
            BASE64_URL.encode(&combined)
        ))
    }

    /// Decrypt a secret value if prefixed with `enc:v1:`; otherwise return legacy plaintext as-is.
    pub fn decrypt_or_legacy(&self, stored: &str) -> Result<String, String> {
        let Some(encoded) = stored.strip_prefix(ENCRYPTED_SECRET_PREFIX) else {
            return Ok(stored.to_string());
        };
        let Some(ref key) = self.key else {
            return Err(format!(
                "Stored LLM API key is encrypted, but {} is not set",
                ENCRYPTION_KEY_ENV
            ));
        };
        let combined = BASE64_URL
            .decode(encoded)
            .map_err(|e| format!("Invalid encrypted secret encoding: {}", e))?;
        if combined.len() < NONCE_LEN + 16 {
            return Err("Encrypted secret is truncated".to_string());
        }
        let (nonce_slice, ct_slice) = combined.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce_slice)
            .map_err(|_| "Invalid AES-256-GCM nonce length".to_string())?;
        let mut buf = ct_slice.to_vec();
        let plaintext = key
            .open_in_place(nonce, Aad::from(b"reasondb:llm_api_key:v1"), &mut buf)
            .map_err(|_| {
                format!(
                    "Failed to decrypt stored LLM API key (check {})",
                    ENCRYPTION_KEY_ENV
                )
            })?;
        String::from_utf8(plaintext.to_vec())
            .map_err(|_| "Decrypted secret is not valid UTF-8".to_string())
    }
}

/// Emit a clear startup warning if `REASONDB_ENCRYPTION_KEY` is not set when persisting LLM keys.
pub fn warn_if_no_encryption_key(context: &str) {
    if !SecretCipher::from_env().is_ok_and(|c| c.is_configured()) {
        warn!(
            "{} is not set: LLM API keys will be persisted to redb without envelope encryption ({}). Set {} to a 32-byte base64 or 64-char hex key for at-rest encryption.",
            ENCRYPTION_KEY_ENV, context, ENCRYPTION_KEY_ENV
        );
    } else {
        info!(
            "At-rest AES-256-GCM encryption enabled via {}",
            ENCRYPTION_KEY_ENV
        );
    }
}

/// Returns true when private/loopback LLM base URLs are explicitly allowed via env var.
pub fn allow_private_llm_base_urls() -> bool {
    std::env::var(ALLOW_PRIVATE_LLM_BASE_URLS_ENV)
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false)
}

/// Return true if an IP address must be blocked by SSRF protections.
/// Covers loopback, RFC1918, link-local, metadata, unspecified, broadcast,
/// CGNAT (`100.64.0.0/10`), IPv6 ULA, and IPv4-mapped IPv6 (`::ffff:x.y.z.w`).
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ipv4(mapped);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
                || (v6.segments()[0] & 0xfe00) == 0xfc00 // ULA fc00::/7
        }
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let octets = v4.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0xc0) == 64; // 100.64.0.0/10
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_unspecified()
        || v4.is_multicast()
        || octets[0] == 0
        || is_cgnat
        || octets == [169, 254, 169, 254] // AWS/GCP/Azure metadata
}

/// Validate an outbound HTTP/HTTPS URL against SSRF rules.
///
/// When `allow_private` is `false`, resolves hostnames via DNS and rejects any
/// literal or resolved IP that is loopback, private, link-local, metadata,
/// CGNAT, unspecified, broadcast, multicast, or IPv4-mapped IPv6 to one of those.
pub fn validate_outbound_url(raw: &str, allow_private: bool) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|e| format!("Invalid URL: {}", e))?;

    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(format!(
                "Unsupported URL scheme '{}'; only http and https are allowed",
                other
            ));
        }
    }

    let host = url
        .host_str()
        .ok_or_else(|| "URL must include a host".to_string())?;
    let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');

    if !allow_private {
        let host_lower = host_unbracketed.to_ascii_lowercase();
        if host_lower == "localhost"
            || host_lower.ends_with(".localhost")
            || host_lower == "metadata.google.internal"
            || host_lower == "metadata.azure.com"
        {
            return Err("URL host is not allowed".to_string());
        }

        if let Ok(ip) = host_unbracketed.parse::<IpAddr>() {
            if is_blocked_ip(ip) {
                return Err("URL host is not allowed".to_string());
            }
        } else {
            let port = url.port_or_known_default().unwrap_or(80);
            let addrs = (host_unbracketed, port)
                .to_socket_addrs()
                .map_err(|e| format!("Failed to resolve URL host '{}': {}", host, e))?;
            let mut saw_any = false;
            for addr in addrs {
                saw_any = true;
                if is_blocked_ip(addr.ip()) {
                    return Err("URL resolves to a disallowed IP address".to_string());
                }
            }
            if !saw_any {
                return Err("URL host did not resolve to any IP address".to_string());
            }
        }
    }

    Ok(url)
}

/// Build a `reqwest::redirect::Policy` that validates every redirect hop for SSRF.
pub fn ssrf_safe_redirect_policy(
    allow_private: bool,
    max_redirects: usize,
) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= max_redirects {
            return attempt.error("too many redirects");
        }
        match validate_outbound_url(attempt.url().as_str(), allow_private) {
            Ok(_) => attempt.follow(),
            Err(reason) => attempt.error(format!("Redirect blocked: {}", reason)),
        }
    })
}

/// Normalize a URL string for safe equality comparison (scheme, host, port, path).
pub fn normalize_url_for_compare(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    let scheme = url.scheme().to_ascii_lowercase();
    let host = url.host_str()?.to_ascii_lowercase();
    let port = url.port();
    let default_port = match scheme.as_str() {
        "http" => Some(80),
        "https" => Some(443),
        _ => None,
    };
    let port_str = match port {
        Some(p) if Some(p) != default_port => format!(":{}", p),
        _ => String::new(),
    };
    let path = url.path().trim_end_matches('/');
    Some(format!("{}://{}{}{}", scheme, host, port_str, path))
}

/// Redact secret material, query parameters (`?key=`, `api_key=`, `token=`),
/// and bearer/API-key patterns from error messages returned to callers.
pub fn redact_secret_from_text(text: &str, secret: Option<&str>) -> String {
    static QUERY_SECRET_RE: OnceLock<Regex> = OnceLock::new();
    static BEARER_RE: OnceLock<Regex> = OnceLock::new();
    static KEY_PREFIX_RE: OnceLock<Regex> = OnceLock::new();

    let mut out = text.to_string();
    if let Some(s) = secret {
        let s = s.trim();
        if s.len() >= 4 {
            out = out.replace(s, "[REDACTED]");
        }
    }

    let query_re = QUERY_SECRET_RE.get_or_init(|| {
        Regex::new(r"(?i)([?&](?:key|api_key|apikey|token|access_token)=)[^&\s\x22\x27)]+").unwrap()
    });
    out = query_re.replace_all(&out, "${1}[REDACTED]").into_owned();

    let bearer_re =
        BEARER_RE.get_or_init(|| Regex::new(r"(?i)(Bearer\s+)[A-Za-z0-9._\-+/=]{8,}").unwrap());
    out = bearer_re.replace_all(&out, "${1}[REDACTED]").into_owned();

    let prefix_re = KEY_PREFIX_RE
        .get_or_init(|| Regex::new(r"\b(?:sk|rdb_live|rdb_test|AIza)[A-Za-z0-9_\-]{8,}").unwrap());
    out = prefix_re.replace_all(&out, "[REDACTED]").into_owned();

    const MAX_LEN: usize = 300;
    if out.chars().count() > MAX_LEN {
        let truncated: String = out.chars().take(MAX_LEN).collect();
        format!("{}...[truncated]", truncated)
    } else {
        out
    }
}

/// Check whether a socket address is a loopback address.
pub fn is_loopback_addr_str(addr: &str) -> bool {
    if let Ok(sock) = addr.parse::<std::net::SocketAddr>() {
        return sock.ip().is_loopback();
    }
    let host = addr
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(addr)
        .trim_start_matches('[')
        .trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_provider_prefers_x25519mlkem768_and_256bit_suites() {
        let provider = pq_crypto_provider();
        assert_eq!(
            provider.kx_groups.first().map(|g| g.name()),
            Some(NamedGroup::X25519MLKEM768)
        );
        assert!(!provider.cipher_suites.is_empty());
        for suite in &provider.cipher_suites {
            assert!(matches!(
                suite.suite(),
                CipherSuite::TLS13_AES_256_GCM_SHA384 | CipherSuite::TLS13_CHACHA20_POLY1305_SHA256
            ));
        }
    }

    #[test]
    fn constant_time_compare_checks_equality_and_length() {
        assert!(constant_time_eq_str("secret-123", "secret-123"));
        assert!(!constant_time_eq_str("secret-123", "secret-124"));
        assert!(!constant_time_eq_str("secret-123", "secret-12"));
        assert!(!constant_time_eq_str("", "a"));
    }

    #[test]
    fn key_hasher_produces_opaque_hmac_digest() {
        let hasher = KeyHasher::ephemeral();
        let h1 = hasher.hash_key_id("rdb_live_supersecret");
        let h2 = hasher.hash_key_id("rdb_live_supersecret");
        let h3 = hasher.hash_key_id("rdb_live_othersecret");
        assert!(h1.starts_with(HMAC_KEY_PREFIX));
        assert!(!h1.contains("supersecret"));
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(hasher.hash_key_id(&h1), h1);
    }

    #[test]
    fn secret_cipher_round_trip_and_legacy_fallback() {
        let key = [0x42u8; 32];
        let cipher = SecretCipher::from_key_bytes(&key).unwrap();
        let encrypted = cipher
            .encrypt_if_configured("sk-my-secret-api-key")
            .unwrap();
        assert!(encrypted.starts_with(ENCRYPTED_SECRET_PREFIX));
        assert!(!encrypted.contains("sk-my-secret-api-key"));
        assert_eq!(
            cipher.decrypt_or_legacy(&encrypted).unwrap(),
            "sk-my-secret-api-key"
        );
        // Legacy plaintext reads safely during migration.
        assert_eq!(
            cipher.decrypt_or_legacy("sk-legacy-plain").unwrap(),
            "sk-legacy-plain"
        );
        // Missing key rejects encrypted records explicitly.
        assert!(SecretCipher::disabled()
            .decrypt_or_legacy(&encrypted)
            .is_err());
    }

    #[test]
    fn parse_32_byte_key_hex_and_base64() {
        let hex_key = "ab".repeat(32);
        assert_eq!(*parse_32_byte_key(&hex_key).unwrap(), [0xabu8; 32]);
        let b64_key = BASE64_STD.encode([0xcd_u8; 32]);
        assert_eq!(*parse_32_byte_key(&b64_key).unwrap(), [0xcdu8; 32]);
        assert!(parse_32_byte_key("too-short").is_err());
    }

    #[test]
    fn ssrf_blocks_private_metadata_cgnat_and_ipv4_mapped() {
        assert!(is_blocked_ip("127.0.0.1".parse().unwrap()));
        assert!(is_blocked_ip("10.0.0.5".parse().unwrap()));
        assert!(is_blocked_ip("172.16.0.1".parse().unwrap()));
        assert!(is_blocked_ip("192.168.1.1".parse().unwrap()));
        assert!(is_blocked_ip("169.254.169.254".parse().unwrap()));
        assert!(is_blocked_ip("100.64.0.1".parse().unwrap()));
        assert!(is_blocked_ip("::1".parse().unwrap()));
        assert!(is_blocked_ip("fe80::1".parse().unwrap()));
        assert!(is_blocked_ip("fc00::1".parse().unwrap()));
        assert!(is_blocked_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_blocked_ip("::ffff:169.254.169.254".parse().unwrap()));
        assert!(is_blocked_ip("::ffff:10.0.0.1".parse().unwrap()));
        assert!(!is_blocked_ip("93.184.216.34".parse().unwrap()));
        assert!(!is_blocked_ip(
            "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()
        ));

        assert!(validate_outbound_url("file:///etc/passwd", false).is_err());
        assert!(validate_outbound_url("http://127.0.0.1:4444/health", false).is_err());
        assert!(validate_outbound_url("http://169.254.169.254/latest", false).is_err());
        assert!(validate_outbound_url("http://localhost:11434/v1", false).is_err());
        assert!(validate_outbound_url("http://[::ffff:127.0.0.1]/x", false).is_err());
        assert!(validate_outbound_url("http://100.64.1.2/x", false).is_err());
        assert!(validate_outbound_url("http://localhost:11434/v1", true).is_ok());
    }

    #[test]
    fn normalize_url_matches_equivalent_endpoints() {
        assert_eq!(
            normalize_url_for_compare("https://api.example.com:443/v1/"),
            normalize_url_for_compare("HTTPS://API.EXAMPLE.COM/v1")
        );
        assert_ne!(
            normalize_url_for_compare("https://api.example.com/v1"),
            normalize_url_for_compare("https://evil.example.com/v1")
        );
    }

    #[test]
    fn redact_secret_strips_query_bearer_and_keys() {
        let msg = "HTTP 401 from https://generativelanguage.googleapis.com/x?key=AIzaSySecret1234567890 Authorization: Bearer my-super-secret-token sk-abcdef1234567890";
        let cleaned = redact_secret_from_text(msg, Some("custom-secret-value"));
        assert!(!cleaned.contains("AIzaSySecret1234567890"));
        assert!(!cleaned.contains("my-super-secret-token"));
        assert!(!cleaned.contains("sk-abcdef1234567890"));
        assert!(cleaned.contains("[REDACTED]"));
    }

    /// Minimal DER helpers to generate an ephemeral self-signed Ed25519 X.509 v3 cert
    /// for `localhost` without committing static private keys or adding test crates.
    fn der_len(len: usize) -> Vec<u8> {
        if len < 0x80 {
            vec![len as u8]
        } else if len <= 0xff {
            vec![0x81, len as u8]
        } else {
            vec![0x82, (len >> 8) as u8, (len & 0xff) as u8]
        }
    }

    fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + 3 + content.len());
        out.push(tag);
        out.extend_from_slice(&der_len(content.len()));
        out.extend_from_slice(content);
        out
    }

    fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = items.iter().flat_map(|v| v.iter().copied()).collect();
        der_tlv(0x30, &body)
    }

    fn der_set(items: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = items.iter().flat_map(|v| v.iter().copied()).collect();
        der_tlv(0x31, &body)
    }

    fn der_oid(oid_bytes: &[u8]) -> Vec<u8> {
        der_tlv(0x06, oid_bytes)
    }

    fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
        let mut body = Vec::with_capacity(1 + bytes.len());
        body.push(0x00);
        body.extend_from_slice(bytes);
        der_tlv(0x03, &body)
    }

    fn generate_ephemeral_localhost_cert() -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();

        // Ed25519 AlgorithmIdentifier: OID 1.3.101.112
        let ed25519_alg = der_seq(&[der_oid(&[0x2b, 0x65, 0x70])]);
        // CN=localhost
        let cn = der_set(&[der_seq(&[
            der_oid(&[0x55, 0x04, 0x03]),
            der_tlv(0x0c, b"localhost"),
        ])]);
        let name = der_seq(&[cn]);
        let validity = der_seq(&[
            der_tlv(0x17, b"250101000000Z"),
            der_tlv(0x17, b"350101000000Z"),
        ]);
        let spki = der_seq(&[
            ed25519_alg.clone(),
            der_bit_string(kp.public_key().as_ref()),
        ]);
        // SAN extension: DNS:localhost (OID 2.5.29.17)
        let san_value = der_seq(&[der_tlv(0x82, b"localhost")]);
        let san_ext = der_seq(&[der_oid(&[0x55, 0x1d, 0x11]), der_tlv(0x04, &san_value)]);
        let extensions = der_tlv(0xa3, &der_seq(&[san_ext]));
        let version = der_tlv(0xa0, &der_tlv(0x02, &[0x02])); // v3
        let serial = der_tlv(0x02, &[0x01]);
        let tbs = der_seq(&[
            version,
            serial,
            ed25519_alg.clone(),
            name.clone(),
            validity,
            name,
            spki,
            extensions,
        ]);
        let sig = kp.sign(&tbs);
        let cert_der = der_seq(&[tbs, ed25519_alg, der_bit_string(sig.as_ref())]);
        let cert = CertificateDer::from(cert_der);
        let key = PrivateKeyDer::try_from(pkcs8.as_ref().to_vec()).unwrap();
        (cert, key)
    }

    #[tokio::test]
    async fn pq_tls13_handshake_negotiates_x25519mlkem768_and_strong_cipher() {
        let (cert, key) = generate_ephemeral_localhost_cert();
        let provider = pq_crypto_provider();

        let server_cfg = Arc::new(
            ServerConfig::builder_with_provider(provider.clone())
                .with_protocol_versions(&[&rustls::version::TLS13])
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![cert.clone()], key)
                .unwrap(),
        );

        let mut roots = RootCertStore::empty();
        roots.add(cert).unwrap();
        let client_cfg = Arc::new(
            ClientConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&rustls::version::TLS13])
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let acceptor = tokio_rustls::TlsAcceptor::from(server_cfg);
        let server_task = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let tls = acceptor.accept(tcp).await.unwrap();
            let (_, conn) = tls.get_ref();
            (
                conn.protocol_version(),
                conn.negotiated_key_exchange_group().map(|g| g.name()),
                conn.negotiated_cipher_suite().map(|s| s.suite()),
            )
        });

        let connector = tokio_rustls::TlsConnector::from(client_cfg);
        let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
        let server_name = rustls_pki_types::ServerName::try_from("localhost").unwrap();
        let client_tls = connector.connect(server_name, tcp).await.unwrap();
        let (_, client_conn) = client_tls.get_ref();
        let client_kx = client_conn
            .negotiated_key_exchange_group()
            .map(|g| g.name());
        let client_suite = client_conn.negotiated_cipher_suite().map(|s| s.suite());

        let (server_ver, server_kx, server_suite) = server_task.await.unwrap();
        assert_eq!(server_ver, Some(rustls::ProtocolVersion::TLSv1_3));
        assert_eq!(client_kx, Some(NamedGroup::X25519MLKEM768));
        assert_eq!(server_kx, Some(NamedGroup::X25519MLKEM768));
        assert!(matches!(
            client_suite,
            Some(CipherSuite::TLS13_AES_256_GCM_SHA384)
                | Some(CipherSuite::TLS13_CHACHA20_POLY1305_SHA256)
        ));
        assert_eq!(client_suite, server_suite);
    }
}
