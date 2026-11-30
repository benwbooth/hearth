//! hearth's AI hub (shell/services/Ai.qml, README "AI"): the `hearth-ai`
//! helper. See hub.rs for the protocol.

pub mod util;
pub mod config;
pub mod models;
pub mod runtimes;
pub mod providers;
pub mod arbiter;
pub mod mcp;
pub mod assistant;
pub mod api;
pub mod hfdl;
pub mod hub;

pub use hub::main;
