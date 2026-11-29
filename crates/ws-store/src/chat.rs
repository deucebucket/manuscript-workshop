//! Chat messages with the research assistant, grouped by conversation.
use crate::{events, Result, Store, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use ws_core::{now_ms, Author, Event};

/// Kind of the event a new chat message emits.
pub const EVENT_CHAT_MESSAGE: &str = "chat.message";

/// Roles a stored message can have. `notice` is a server note (refusal, loop).
pub const CHAT_ROLES: [&str; 3] = ["user", "assistant", "notice"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatMessage {
    pub id: i64,
    pub conversation: String,
    pub author: Author,
    pub role: String,
    pub content: String,
    pub meta: Value,
    pub ts_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatConversation {
    pub id: String,
    /// The first user message, shortened.
    pub title: String,
    pub messages: i64,
    pub updated_ms: i64,
}

impl Store {
    pub fn add_chat_message(&self, conversation: &str, author: &Author, role: &str, content: &str, meta: Value) -> Result<(ChatMessage, Event)> {
        if !CHAT_ROLES.contains(&role) {
            return Err(StoreError::Invalid(format!("unknown chat role {role:?}")));
        }
        if conversation.is_empty() {
            return Err(StoreError::Invalid("empty conversation id".into()));
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let ts_ms = now_ms();
        tx.execute(
            "INSERT INTO chat_messages (conversation, author, role, content, meta, ts_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![conversation, author.to_string(), role, content, serde_json::to_string(&meta)?, ts_ms],
        )?;
        let id = tx.last_insert_rowid();
        let ev = events::insert(&tx, author, EVENT_CHAT_MESSAGE, json!({"conversation": conversation, "id": id, "role": role}))?;
        tx.commit()?;
        let msg = ChatMessage { id, conversation: conversation.into(), author: author.clone(), role: role.into(), content: content.into(), meta, ts_ms };
        Ok((msg, ev))
    }

    pub fn chat_messages(&self, conversation: &str) -> Result<Vec<ChatMessage>> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT id, conversation, author, role, content, meta, ts_ms FROM chat_messages WHERE conversation = ?1 ORDER BY id",
        )?;
        let rows = st.query_map(params![conversation], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, conversation, author, role, content, meta, ts_ms) = row?;
            out.push(ChatMessage {
                id,
                conversation,
                author: author.parse().map_err(|e| StoreError::Corrupt(format!("chat author: {e}")))?,
                role,
                content,
                meta: serde_json::from_str(&meta)?,
                ts_ms,
            });
        }
        Ok(out)
    }

    /// Who started a conversation (the author of its first message), if it exists.
    pub fn chat_owner(&self, conversation: &str) -> Result<Option<Author>> {
        let conn = self.conn();
        let owner: Option<String> = conn
            .query_row(
                "SELECT author FROM chat_messages WHERE conversation = ?1 ORDER BY id LIMIT 1",
                params![conversation],
                |r| r.get(0),
            )
            .optional()?;
        owner.map(|a| a.parse().map_err(|e| StoreError::Corrupt(format!("chat author: {e}")))).transpose()
    }

    /// Conversations started by `owner`, most recently active first.
    pub fn chat_conversations(&self, owner: &Author) -> Result<Vec<ChatConversation>> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT c.conversation, COUNT(*), MAX(c.ts_ms), MAX(c.id),
                    COALESCE((SELECT content FROM chat_messages f WHERE f.conversation = c.conversation AND f.role = 'user' ORDER BY f.id LIMIT 1), '')
             FROM chat_messages c
             WHERE (SELECT o.author FROM chat_messages o WHERE o.conversation = c.conversation ORDER BY o.id LIMIT 1) = ?1
             GROUP BY c.conversation ORDER BY MAX(c.id) DESC LIMIT 200",
        )?;
        let rows = st.query_map(params![owner.to_string()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(4)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (id, messages, updated_ms, first) = row?;
            let title: String = first.chars().take(80).collect();
            out.push(ChatConversation { id, title, messages, updated_ms });
        }
        Ok(out)
    }
}
