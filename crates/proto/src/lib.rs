//! Protobuf messages and ConnectRPC service stubs generated from `proto/` by `buf generate`
//! (`just src gen`). Do not edit `src/gen/`; `just src check-gen` and CI fail if it drifts.
//!
//! - [`proto`]: messages, e.g. `proto::rustnext::v1::GreetRequest` (plus zero-copy views)
//! - [`connect`]: service traits, servers and clients, e.g. `connect::rustnext::v1::GreetService`

#[rustfmt::skip]
#[path = "gen/buffa/mod.rs"]
pub mod proto;

#[rustfmt::skip]
#[path = "gen/connect/mod.rs"]
pub mod connect;
