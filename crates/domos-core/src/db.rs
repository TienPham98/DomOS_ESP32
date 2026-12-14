use anyhow::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::str::FromStr;

pub async fn connect_and_migrate(database_url: &str) -> Result<SqlitePool> {
    let sqlite_url = if database_url.starts_with("sqlite:") {
        database_url.to_string()
    } else {
        tracing::warn!(
            "Non-SQLite DATABASE_URL detected; using local SQLite domos.db for embedded persistence"
        );
        "sqlite://domos.db?mode=rwc".to_string()
    };

    let options = SqliteConnectOptions::from_str(&sqlite_url)?
        .create_if_missing(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;

    run_schema(&pool).await?;
    Ok(pool)
}

pub async fn run_schema(pool: &SqlitePool) -> Result<()> {
    let statements = [
        r#"CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            email TEXT UNIQUE NOT NULL,
            name TEXT NOT NULL,
            password_hash TEXT NOT NULL,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS devices (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            mac TEXT NOT NULL DEFAULT '',
            ip TEXT NOT NULL DEFAULT '',
            firmware TEXT NOT NULL DEFAULT '0.1.0',
            theme_id TEXT,
            online INTEGER NOT NULL DEFAULT 0,
            last_seen TEXT NOT NULL,
            rssi INTEGER NOT NULL DEFAULT 0,
            storage_used INTEGER NOT NULL DEFAULT 0,
            storage_total INTEGER NOT NULL DEFAULT 7340032
        )"#,
        r#"CREATE TABLE IF NOT EXISTS themes (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            primary_color TEXT NOT NULL,
            bg_color TEXT NOT NULL,
            font TEXT NOT NULL,
            clock_style TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS wallpapers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            thumbnail_url TEXT NOT NULL,
            width INTEGER NOT NULL,
            height INTEGER NOT NULL,
            size_bytes INTEGER NOT NULL,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS photos (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            thumbnail_url TEXT NOT NULL,
            media_type TEXT NOT NULL DEFAULT 'image',
            width INTEGER NOT NULL,
            height INTEGER NOT NULL,
            size_bytes INTEGER NOT NULL,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS firmware_versions (
            id TEXT PRIMARY KEY,
            version TEXT NOT NULL,
            notes TEXT NOT NULL DEFAULT '',
            url TEXT NOT NULL,
            size INTEGER NOT NULL,
            created_at TEXT NOT NULL
        )"#,
    ];

    for sql in statements {
        sqlx::query(sql).execute(pool).await?;
    }
    Ok(())
}
