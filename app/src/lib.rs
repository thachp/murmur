// Supplies a lock that some dependencies need; Windows can fail to link without it.
use critical_section as _;

pub mod crowd;
pub mod engine;
pub mod net;
pub mod ui;
pub mod vault;
pub mod wipe;
