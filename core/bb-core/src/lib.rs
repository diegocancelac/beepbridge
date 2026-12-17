//! BeepBridge core: framing, pairing, sessions, messages and ledger rules.
//!
//! This crate is sans-IO. It owns no sockets, threads, clocks or storage; callers feed
//! bytes in and get bytes and events out, and inject randomness and time.
//! See `docs/SPEC.md` §3 and §6.
pub mod frame;
pub mod ident;
pub mod intro;
pub mod ledger;
pub mod msg;
pub mod noise;
pub mod pair_uri;
pub mod pairing;
pub mod profile;
pub mod rng;
pub mod session;
pub mod time;
