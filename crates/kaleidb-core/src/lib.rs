//! Kaleidb core: drivers, safety checks, local store and the connection manager.
//! Used by the Tauri app (src-tauri) and the MCP server (crates/kaleidb-mcp).
pub mod driver;
pub mod drivers;
pub mod error;
pub mod manager;
pub mod model;
pub mod safety;
pub mod store;

pub use driver::Driver;
pub use error::{Error, Result};
pub use manager::{Manager, Source};
pub use store::Store;
