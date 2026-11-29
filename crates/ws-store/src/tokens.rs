use crate::{Result, Store};
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};
use ws_core::{now_ms, Author};

fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

impl Store {
    /// Create an agent token. The plaintext is returned once; only its sha256 is stored.
    pub fn add_agent_token(&self, name: &str) -> Result<String> {
        let bytes: [u8; 32] = rand::random();
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        self.conn().execute(
            "INSERT INTO agent_tokens (token_sha256, name, created_ms) VALUES (?1, ?2, ?3)",
            params![hash(&token), name, now_ms()],
        )?;
        Ok(token)
    }

    pub fn resolve_token(&self, token: &str) -> Result<Option<Author>> {
        let name: Option<String> = self
            .conn()
            .query_row("SELECT name FROM agent_tokens WHERE token_sha256 = ?1", params![hash(token)], |r| r.get(0))
            .optional()?;
        Ok(name.map(Author::Agent))
    }
}
