//! A chemical inquiry cannot create space for the oil from the same run.
use super::InitialWorld;

pub(super) fn with_oil_room(world: &InitialWorld, center: &str,
    lines: &[(i64, f64, f64)], installed: f64) -> f64 {
    // The installed total also contains independent chemical works. Only
    // deduct the co-product of still batches that cannot fit. Earlier buyers
    // of chemicals are netted once by the caller, across both kinds of plant.
    let (mut held, target) = world.macro_economy.joint_position(center, "kerosene");
    let mut blocked = 0.;
    for &(batches, oil, chemicals) in lines {
        if chemicals == 0. {
            // Black Town has to run the original still before the added
            // equipment. Its first batch produces only marketable kerosene.
            held += oil * batches as f64;
            continue;
        }
        let ceiling = (2. * target).max(oil);
        let fit = ((ceiling - held).max(0.) / oil).floor().min(batches as f64);
        held += fit * oil;
        blocked += (batches as f64 - fit) * chemicals;
    }
    (installed - blocked).max(0.)
}
