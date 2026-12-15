//! Read-only interchange for resource observation. Producers own all writes;
//! only an observer-filtered projection may reach renderers or the UI.
pub mod contract;

pub mod hoards_treasures;
pub mod natural_and_transit;
pub mod map_projection;
