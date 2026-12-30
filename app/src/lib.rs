// Supplies the lock that libp2p's mDNS parser needs; Windows fails to link without it.
use critical_section as _;

pub mod engine;
pub mod net;
