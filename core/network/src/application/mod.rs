//! The two replaceable ports and the port conformance suite (`ADR-0010` §1).

pub mod conformance;
pub mod ports;

pub use ports::{Hop, HttpTransport, PolicyVerdict, RequestPolicy};
