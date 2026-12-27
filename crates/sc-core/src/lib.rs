//! Pure-integer deterministic Rust simulation kernel for StarCompany V2.

pub mod hooks;
pub mod milli;
pub mod v2;

pub use hooks::CoreError;
pub use milli::Milli;
