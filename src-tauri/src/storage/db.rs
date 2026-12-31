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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyUsageRow {
    pub date_key: String,
    pub provider_id: String,
    pub request_count: u64,
    pub est_input_chars: u64,
    pub est_output_chars: u64,
    pub est_total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionAuditRow {
    pub id: i64,
    pub created_at_unix: u64,
    pub user_command: String,
    pub action_label: String,
    pub ok: bool,
    pub output_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserMemoryRow {
    pub id: String,
    pub content: String,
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

/// Converts unix seconds to UTC `YYYY-MM-DD` without extra date crates.
pub fn utc_date_key(unix_secs: u64) -> String {
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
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
            PRAGMA busy_timeout = 5000;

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

            CREATE TABLE IF NOT EXISTS usage_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                date_key TEXT NOT NULL,
                provider_id TEXT NOT NULL,
                request_count INTEGER NOT NULL DEFAULT 0,
                est_input_chars INTEGER NOT NULL DEFAULT 0,
                est_output_chars INTEGER NOT NULL DEFAULT 0,
                UNIQUE(date_key, provider_id)
            );

            CREATE TABLE IF NOT EXISTS action_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at_unix INTEGER NOT NULL,
                user_command TEXT NOT NULL,
                action_label TEXT NOT NULL,
                ok INTEGER NOT NULL,
                output_summary TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS user_memories (
                id TEXT PRIMARY KEY,
                content TEXT NOT NULL,
                created_at_unix INTEGER NOT NULL
            );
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

    pub fn record_usage(
        &self,
        provider_id: &str,
        input_chars: usize,
        output_chars: usize,
    ) -> Result<(), String> {
        let date_key = utc_date_key(now_unix());
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute(
            "INSERT INTO usage_logs (date_key, provider_id, request_count, est_input_chars, est_output_chars)
             VALUES (?1, ?2, 1, ?3, ?4)
             ON CONFLICT(date_key, provider_id) DO UPDATE SET
               request_count = request_count + 1,
               est_input_chars = est_input_chars + excluded.est_input_chars,
               est_output_chars = est_output_chars + excluded.est_output_chars",
            params![date_key, provider_id, input_chars as i64, output_chars as i64],
        )
        .map_err(|e| format!("SQLite record_usage error: {e}"))?;
        Ok(())
    }

    pub fn get_today_usage(&self) -> Result<Vec<DailyUsageRow>, String> {
        let date_key = utc_date_key(now_unix());
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT date_key, provider_id, request_count, est_input_chars, est_output_chars
                 FROM usage_logs
                 WHERE date_key = ?1
                 ORDER BY request_count DESC",
            )
            .map_err(|e| format!("SQLite get_today_usage prepare error: {e}"))?;

        let rows = stmt
            .query_map(params![date_key], |row| {
                let in_chars = row.get::<_, i64>(3)?.max(0) as u64;
                let out_chars = row.get::<_, i64>(4)?.max(0) as u64;
                Ok(DailyUsageRow {
                    date_key: row.get(0)?,
                    provider_id: row.get(1)?,
                    request_count: row.get::<_, i64>(2)?.max(0) as u64,
                    est_input_chars: in_chars,
                    est_output_chars: out_chars,
                    est_total_tokens: (in_chars + out_chars) / 4,
                })
            })
            .map_err(|e| format!("SQLite get_today_usage query error: {e}"))?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("SQLite usage row error: {e}"))?);
        }
        Ok(list)
    }

    pub fn get_today_total_tokens(&self) -> u64 {
        self.get_today_usage()
            .map(|rows| rows.iter().map(|r| r.est_total_tokens).sum())
            .unwrap_or(0)
    }

    pub fn record_action_log(
        &self,
        user_command: &str,
        action_label: &str,
        ok: bool,
        output_summary: &str,
    ) -> Result<(), String> {
        let now = now_unix();
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        let clean_cmd: String = user_command.chars().take(180).collect();
        let clean_out: String = output_summary.chars().take(240).collect();
        conn.execute(
            "INSERT INTO action_logs (created_at_unix, user_command, action_label, ok, output_summary)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now as i64, clean_cmd, action_label, if ok { 1 } else { 0 }, clean_out],
        )
        .map_err(|e| format!("SQLite record_action_log error: {e}"))?;
        Ok(())
    }

    pub fn list_action_logs(&self, query: Option<&str>, limit: usize) -> Result<Vec<ActionAuditRow>, String> {
        let cap = limit.clamp(1, 200) as i64;
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        let q = query.map(str::trim).filter(|s| !s.is_empty());
        let mut list = Vec::new();
        if let Some(needle) = q {
            let pattern = format!("%{needle}%");
            let mut stmt = conn
                .prepare(
                    "SELECT id, created_at_unix, user_command, action_label, ok, output_summary
                     FROM action_logs
                     WHERE user_command LIKE ?1 OR action_label LIKE ?1 OR output_summary LIKE ?1
                     ORDER BY id DESC LIMIT ?2",
                )
                .map_err(|e| format!("SQLite list_action_logs error: {e}"))?;
            let rows = stmt
                .query_map(params![pattern, cap], |row| {
                    Ok(ActionAuditRow {
                        id: row.get(0)?,
                        created_at_unix: row.get::<_, i64>(1)?.max(0) as u64,
                        user_command: row.get(2)?,
                        action_label: row.get(3)?,
                        ok: row.get::<_, i64>(4)? != 0,
                        output_summary: row.get(5)?,
                    })
                })
                .map_err(|e| format!("SQLite action_logs query error: {e}"))?;
            for item in rows {
                list.push(item.map_err(|e| format!("SQLite action row error: {e}"))?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT id, created_at_unix, user_command, action_label, ok, output_summary
                     FROM action_logs ORDER BY id DESC LIMIT ?1",
                )
                .map_err(|e| format!("SQLite list_action_logs error: {e}"))?;
            let rows = stmt
                .query_map(params![cap], |row| {
                    Ok(ActionAuditRow {
                        id: row.get(0)?,
                        created_at_unix: row.get::<_, i64>(1)?.max(0) as u64,
                        user_command: row.get(2)?,
                        action_label: row.get(3)?,
                        ok: row.get::<_, i64>(4)? != 0,
                        output_summary: row.get(5)?,
                    })
                })
                .map_err(|e| format!("SQLite action_logs query error: {e}"))?;
            for item in rows {
                list.push(item.map_err(|e| format!("SQLite action row error: {e}"))?);
            }
        }
        Ok(list)
    }

    pub fn clear_action_logs(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute("DELETE FROM action_logs", [])
            .map_err(|e| format!("SQLite clear_action_logs error: {e}"))?;
        Ok(())
    }

    pub fn add_memory(&self, content: &str) -> Result<UserMemoryRow, String> {
        let clean = content.trim();
        if clean.is_empty() {
            return Err("Isi memori tidak boleh kosong.".to_string());
        }
        let id = Uuid::new_v4().to_string();
        let now = now_unix();
        let clipped: String = clean.chars().take(240).collect();
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute(
            "INSERT INTO user_memories (id, content, created_at_unix) VALUES (?1, ?2, ?3)",
            params![id, clipped, now as i64],
        )
        .map_err(|e| format!("SQLite add_memory error: {e}"))?;
        Ok(UserMemoryRow {
            id,
            content: clipped,
            created_at_unix: now,
        })
    }

    pub fn list_memories(&self) -> Result<Vec<UserMemoryRow>, String> {
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, content, created_at_unix FROM user_memories ORDER BY created_at_unix DESC LIMIT 50")
            .map_err(|e| format!("SQLite list_memories error: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(UserMemoryRow {
                    id: row.get(0)?,
                    content: row.get(1)?,
                    created_at_unix: row.get::<_, i64>(2)?.max(0) as u64,
                })
            })
            .map_err(|e| format!("SQLite list_memories query error: {e}"))?;
        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("SQLite memory row error: {e}"))?);
        }
        Ok(list)
    }

    pub fn delete_memory(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite mutex poisoned".to_string())?;
        conn.execute("DELETE FROM user_memories WHERE id = ?1", params![id])
            .map_err(|e| format!("SQLite delete_memory error: {e}"))?;
        Ok(())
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

    #[test]
    fn tracks_daily_usage_and_estimates_tokens() {
        let db = OrionDb::open_in_memory().expect("in-memory db");
        db.record_usage("gemini", 400, 800).expect("usage 1");
        db.record_usage("gemini", 200, 200).expect("usage 2");
        db.record_usage("ollama", 100, 300).expect("usage ollama");

        let rows = db.get_today_usage().expect("today usage");
        assert_eq!(rows.len(), 2);
        let gemini = rows.iter().find(|r| r.provider_id == "gemini").unwrap();
        assert_eq!(gemini.request_count, 2);
        assert_eq!(gemini.est_total_tokens, 400);
        assert_eq!(utc_date_key(0), "1970-01-01");
    }

    #[test]
    fn records_and_searches_action_logs_and_user_memories() {
        let db = OrionDb::open_in_memory().expect("in-memory db");
        db.record_action_log("buka chrome", "Buka aplikasi chrome", true, "OK")
            .expect("log 1");
        db.record_action_log("minimize explorer", "Minimize \"file explorer\"", true, "Minimized")
            .expect("log 2");
        assert_eq!(db.list_action_logs(None, 20).expect("all logs").len(), 2);
        assert_eq!(db.list_action_logs(Some("chrome"), 20).expect("filtered").len(), 1);
        db.clear_action_logs().expect("clear logs");
        assert!(db.list_action_logs(None, 20).expect("empty logs").is_empty());

        let m = db.add_memory("Browser favorit: Edge").expect("add mem");
        assert_eq!(db.list_memories().expect("list mem").len(), 1);
        db.delete_memory(&m.id).expect("del mem");
        assert!(db.list_memories().expect("empty mem").is_empty());
    }
}
