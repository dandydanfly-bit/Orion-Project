//! Local SQLite storage for chat conversations & rolling context window.
//! Privacy rule (`docs/SECURITY_PRIVACY.md`): screenshot/image bytes are NEVER stored on disk.
//! Only text messages and attachment filenames (`attachment_names_json`) are persisted.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::ai::{ChatMessage, ChatRole};

const DB_FILE_NAME: &str = "orion_history.sqlite3";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub created_at_unix: u64,
    pub updated_at_unix: u64,
    pub message_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: String,
    pub conversation_id: String,
    pub role: ChatRole,
    pub content: String,
    pub attachment_names: Vec<String>,
    pub provider_id: Option<String>,
    pub created_at_unix: u64,
}

pub struct OrionDb {
    conn: Mutex<Connection>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn role_to_str(role: &ChatRole) -> &'static str {
    match role {
        ChatRole::User => "user",
        ChatRole::Assistant => "assistant",
        ChatRole::System => "system",
    }
}

fn str_to_role(raw: &str) -> ChatRole {
    match raw {
        "assistant" => ChatRole::Assistant,
        "system" => ChatRole::System,
        _ => ChatRole::User,
    }
}

/// Builds a concise conversation title from the first user message (max 48 chars).
pub fn derive_title(prompt: &str) -> String {
    let single_line = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.is_empty() {
        return "Percakapan Baru".to_string();
    }
    let chars: Vec<char> = single_line.chars().collect();
    if chars.len() <= 48 {
        single_line
    } else {
        let truncated: String = chars[..47].iter().collect();
        format!("{truncated}…")
    }
}

fn db_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Gagal menentukan app_data_dir: {e}"))?;
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder data SQLite: {e}"))?;
    }
    Ok(dir.join(DB_FILE_NAME))
}

impl OrionDb {
    pub fn open_for_app(app: &AppHandle) -> Self {
        match db_path(app).and_then(|p| Self::open_path(&p)) {
            Ok(db) => db,
            Err(err) => {
                eprintln!("[Orion] SQLite fallback ke memory DB: {err}");
                Self::open_in_memory().expect("in-memory SQLite initialization failed")
            }
        }
    }

    pub fn open_path(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("SQLite open error: {e}"))?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| format!("SQLite memory error: {e}"))?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute_batch(
            "
            PRAGMA foreign_keys = ON;
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;

            CREATE TABLE IF NOT EXISTS conversations (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                created_at_unix INTEGER NOT NULL,
                updated_at_unix INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                conversation_id TEXT NOT NULL,
                role TEXT NOT NULL CHECK(role IN ('user', 'assistant', 'system')),
                content TEXT NOT NULL,
                attachment_names_json TEXT NOT NULL DEFAULT '[]',
                provider_id TEXT,
                created_at_unix INTEGER NOT NULL,
                FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_messages_conv_time
                ON messages (conversation_id, created_at_unix);
            CREATE INDEX IF NOT EXISTS idx_conversations_updated
                ON conversations (updated_at_unix DESC);
            ",
        )
        .map_err(|e| format!("SQLite schema error: {e}"))
    }

    pub fn create_conversation(&self, title: &str) -> Result<ConversationSummary, String> {
        let id = Uuid::new_v4().to_string();
        let now = now_unix();
        let clean_title = derive_title(title);
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute(
            "INSERT INTO conversations (id, title, created_at_unix, updated_at_unix) VALUES (?1, ?2, ?3, ?4)",
            params![id, clean_title, now as i64, now as i64],
        )
        .map_err(|e| format!("SQLite create_conversation error: {e}"))?;

        Ok(ConversationSummary {
            id,
            title: clean_title,
            created_at_unix: now,
            updated_at_unix: now,
            message_count: 0,
        })
    }

    /// Reuses an existing conversation if it exists, otherwise creates a new one.
    pub fn ensure_conversation(
        &self,
        existing_id: Option<&str>,
        fallback_title: &str,
    ) -> Result<String, String> {
        if let Some(id) = existing_id.filter(|s| !s.trim().is_empty()) {
            let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
            let found: Option<String> = conn
                .query_row(
                    "SELECT id FROM conversations WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .ok();
            if let Some(conv_id) = found {
                return Ok(conv_id);
            }
        }
        Ok(self.create_conversation(fallback_title)?.id)
    }

    pub fn list_conversations(&self, limit: usize) -> Result<Vec<ConversationSummary>, String> {
        let cap = limit.clamp(1, 100) as i64;
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "
                SELECT c.id, c.title, c.created_at_unix, c.updated_at_unix, COUNT(m.id)
                FROM conversations c
                LEFT JOIN messages m ON m.conversation_id = c.id
                GROUP BY c.id
                ORDER BY c.updated_at_unix DESC, c.rowid DESC
                LIMIT ?1
                ",
            )
            .map_err(|e| format!("SQLite list_conversations prepare error: {e}"))?;

        let rows = stmt
            .query_map(params![cap], |row| {
                Ok(ConversationSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    created_at_unix: row.get::<_, i64>(2)?.max(0) as u64,
                    updated_at_unix: row.get::<_, i64>(3)?.max(0) as u64,
                    message_count: row.get::<_, i64>(4)?.max(0) as u64,
                })
            })
            .map_err(|e| format!("SQLite list_conversations query error: {e}"))?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("SQLite row error: {e}"))?);
        }
        Ok(list)
    }

    /// Returns the most recent `limit` messages ordered oldest -> newest for display/context.
    pub fn get_messages(
        &self,
        conversation_id: &str,
        limit: usize,
    ) -> Result<Vec<StoredMessage>, String> {
        let cap = limit.clamp(1, 200) as i64;
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "
                SELECT id, conversation_id, role, content, attachment_names_json, provider_id, created_at_unix
                FROM (
                    SELECT id, conversation_id, role, content, attachment_names_json, provider_id, created_at_unix, rowid
                    FROM messages
                    WHERE conversation_id = ?1
                    ORDER BY created_at_unix DESC, rowid DESC
                    LIMIT ?2
                )
                ORDER BY created_at_unix ASC, rowid ASC
                ",
            )
            .map_err(|e| format!("SQLite get_messages prepare error: {e}"))?;

        let rows = stmt
            .query_map(params![conversation_id, cap], |row| {
                let role_raw: String = row.get(2)?;
                let att_json: String = row.get(4)?;
                let attachment_names: Vec<String> =
                    serde_json::from_str(&att_json).unwrap_or_default();
                Ok(StoredMessage {
                    id: row.get(0)?,
                    conversation_id: row.get(1)?,
                    role: str_to_role(&role_raw),
                    content: row.get(3)?,
                    attachment_names,
                    provider_id: row.get(5)?,
                    created_at_unix: row.get::<_, i64>(6)?.max(0) as u64,
                })
            })
            .map_err(|e| format!("SQLite get_messages query error: {e}"))?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("SQLite message row error: {e}"))?);
        }
        Ok(list)
    }

    /// Loads the rolling context window (latest `max_messages`) for LLM calls.
    pub fn get_recent_context(
        &self,
        conversation_id: &str,
        max_messages: usize,
    ) -> Result<Vec<ChatMessage>, String> {
        let msgs = self.get_messages(conversation_id, max_messages)?;
        Ok(msgs
            .into_iter()
            .map(|m| ChatMessage {
                role: m.role,
                content: m.content,
            })
            .collect())
    }

    pub fn append_message(
        &self,
        conversation_id: &str,
        role: ChatRole,
        content: &str,
        attachment_names: &[String],
        provider_id: Option<&str>,
    ) -> Result<StoredMessage, String> {
        let id = Uuid::new_v4().to_string();
        let now = now_unix();
        let att_json =
            serde_json::to_string(attachment_names).unwrap_or_else(|_| "[]".to_string());
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;

        conn.execute(
            "INSERT INTO messages (id, conversation_id, role, content, attachment_names_json, provider_id, created_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                conversation_id,
                role_to_str(&role),
                content,
                att_json,
                provider_id,
                now as i64
            ],
        )
        .map_err(|e| format!("SQLite append_message error: {e}"))?;

        conn.execute(
            "UPDATE conversations SET updated_at_unix = ?1 WHERE id = ?2",
            params![now as i64, conversation_id],
        )
        .map_err(|e| format!("SQLite update conversation timestamp error: {e}"))?;

        Ok(StoredMessage {
            id,
            conversation_id: conversation_id.to_string(),
            role,
            content: content.to_string(),
            attachment_names: attachment_names.to_vec(),
            provider_id: provider_id.map(|s| s.to_string()),
            created_at_unix: now,
        })
    }

    pub fn delete_conversation(&self, conversation_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute(
            "DELETE FROM conversations WHERE id = ?1",
            params![conversation_id],
        )
        .map_err(|e| format!("SQLite delete_conversation error: {e}"))?;
        Ok(())
    }

    pub fn clear_all(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute_batch("DELETE FROM messages; DELETE FROM conversations;")
            .map_err(|e| format!("SQLite clear_all error: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_crud_and_rolling_context_window() {
        let db = OrionDb::open_in_memory().expect("in-memory db");
        let conv = db
            .create_conversation("Diskusi borrow checker di Rust main.rs untuk proyek Orion yang panjang sekali")
            .expect("create conv");
        assert!(conv.title.ends_with('…'));

        for i in 1..=14 {
            let role = if i % 2 == 1 {
                ChatRole::User
            } else {
                ChatRole::Assistant
            };
            db.append_message(&conv.id, role, &format!("msg-{i}"), &[], Some("gemini"))
                .expect("append");
        }

        let context = db.get_recent_context(&conv.id, 6).expect("context");
        assert_eq!(context.len(), 6);
        assert_eq!(context[0].content, "msg-9");
        assert_eq!(context[5].content, "msg-14");

        let list = db.list_conversations(10).expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].message_count, 14);

        db.delete_conversation(&conv.id).expect("delete");
        assert!(db.list_conversations(10).expect("list after").is_empty());
        assert!(db.get_messages(&conv.id, 20).expect("cascade msgs").is_empty());
    }

    #[test]
    fn ensures_fallback_conversation_and_stores_names_only() {
        let db = OrionDb::open_in_memory().expect("in-memory db");
        let id = db
            .ensure_conversation(Some("missing-id"), "Halo Orion")
            .expect("ensure");
        db.append_message(
            &id,
            ChatRole::User,
            "Cek file ini",
            &["main.rs".to_string(), "screenshot.png".to_string()],
            None,
        )
        .expect("append");
        let msgs = db.get_messages(&id, 10).expect("msgs");
        assert_eq!(msgs[0].attachment_names, vec!["main.rs", "screenshot.png"]);
        db.clear_all().expect("clear");
        assert!(db.list_conversations(10).expect("empty").is_empty());
    }
}
