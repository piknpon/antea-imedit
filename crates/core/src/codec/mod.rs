//! Códecs y transformaciones de píxeles.
//!
//! Todo aquí es **síncrono y CPU-bound**: se ejecuta en el planificador, nunca en
//! el hilo de la UI ni en el reactor de tokio.

pub mod budget;
pub mod decode;
pub mod encode;
pub mod resize;

pub use budget::{ByteBudget, Permit};
pub use decode::{DecodeLimits, decode, probe, probe_reader};
pub use encode::{DEFAULT_JPEG_QUALITY, ExportFormat, encode};
pub use resize::{ResizeQuality, preview, resize_into};
