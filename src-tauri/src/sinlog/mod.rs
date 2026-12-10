//! SinLog-specific tools (Phase 5): read-only server overview and logs over SSH,
//! Laravel queues, cross-customer queries, schema diff, replica, dashboard.
pub mod diff;
pub mod diskusage;
pub mod docker;
pub mod health;
pub mod laravel;
pub mod host;
pub mod live;
pub mod logs;
pub mod machost;
pub mod procs;
pub mod svcdiag;
pub mod system;
pub mod multi;
pub mod multicmd;
pub mod queues;
pub mod runner;
pub mod timeline;
pub mod units;
