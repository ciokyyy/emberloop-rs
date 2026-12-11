#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
//! Model proxy: routing by Session token, usage metering, Ponytail and policy
//! injection, stored splices, and the native billion-context backend.

mod carry;
pub mod compressor;
pub mod context;
mod encoding;
mod history;
mod marker;
pub mod meter;
pub mod nudge;
mod protect;
pub mod server;
mod spanmatch;
pub mod splice;
mod submit;
pub mod token;
mod tokens;
mod turnkeys;
pub mod wire;

pub use compressor::{
    CompressCall, CompressPolicy, Compressor, CompressorStatus, DecompressCall, NativeCompressor,
    SearchHit, SearchReport,
};
pub use server::{router, ProxyConfig, ProxyState};
pub use splice::{Splice, SpliceReport, SpliceStore};
pub use token::{TokenError, TokenSigner};
