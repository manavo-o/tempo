//! Review state and card presentation shared by desktop and future native clients.
#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod presentation;
pub mod study;
#[cfg(any(feature = "ffi", feature = "mcp"))]
pub mod theme;
