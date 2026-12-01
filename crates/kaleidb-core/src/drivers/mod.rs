//! One module per engine. `connect` is the only entry point the manager uses.
use crate::driver::Driver;
use crate::error::{Error, Result};
use crate::model::{ConnectionConfig, DbKind};
use std::sync::Arc;

pub mod sql_common;
pub mod postgres;
pub mod mysql;
pub mod sqlite;
pub mod mongo;
pub mod redis;
pub mod qdrant;
pub mod chroma;

/// Opens a live connection. `password` comes from the OS keychain (or the dialog when testing).
pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Arc<dyn Driver>> {
    Ok(match cfg.kind {
        DbKind::Postgres => Arc::new(postgres::PostgresDriver::connect(cfg, password).await?),
        DbKind::Mysql | DbKind::Mariadb => Arc::new(mysql::MysqlDriver::connect(cfg, password).await?),
        DbKind::Sqlite => Arc::new(sqlite::SqliteDriver::connect(cfg).await?),
        DbKind::Mongodb => Arc::new(mongo::MongoDriver::connect(cfg, password).await?),
        DbKind::Redis => Arc::new(redis::RedisDriver::connect(cfg, password).await?),
        DbKind::Qdrant => Arc::new(qdrant::QdrantDriver::connect(cfg, password).await?),
        DbKind::Chroma => Arc::new(chroma::ChromaDriver::connect(cfg, password).await?),
        other => return Err(Error::Unsupported(format!("{other:?} support is coming soon"))),
    })
}
