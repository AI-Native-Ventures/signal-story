//! Websites: what the publisher keeps to do for a site after the owner pays.
//!
//! This task adds the outbox ([`outbox`]). The slug, GitHub commit, Cloudflare publish and live
//! check land in later tasks (P3-T26 and P3-T27), each as its own file here.

pub mod outbox;
