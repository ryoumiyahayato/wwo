//! One real close. The native wire must preserve the original factory
//! payment and reject a different receipt even if the study is unfinished.
use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
use std::{collections::BTreeMap, io};

#[test]
fn tech_native_first_close_practice_requires_original_receipt() -> io::Result<()> {
    let bootstrap = WorldBootstrap::load()?;
    let mut world = bootstrap.create("german_empire")?;
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    let mut save = world.snapshot();
    let (owner, topics) = save["technology_v2"]["practice"].as_object().unwrap().iter().next()
        .expect("a paid industrial shift at the first close");
    let (subject, samples) = topics.as_object().unwrap().iter().next().unwrap();
    let (owner, subject) = (owner.clone(), subject.clone());
    assert_eq!(samples[0]["day"], 1);
    let receipt = samples[0]["receipt"].as_str().unwrap().to_owned();
    assert_eq!(world.ledger.payment_minute(&receipt), Some(MINUTES_PER_DAY));
    assert!(world.workshop_license_receipts().any(|key| key == receipt));
    drop(world);
    let loaded = bootstrap.restore_native(serde_json::from_value(save.clone())?)?;
    assert_eq!(loaded.ledger.payment_minute(&receipt), Some(MINUTES_PER_DAY));
    assert!(loaded.workshop_license_receipts().any(|key| key == receipt));
    assert!(!loaded.technology_known_by(&owner, &subject, 1));
    drop(loaded);
    save["technology_v2"]["practice"][&owner][&subject][0]["receipt"] = format!("{receipt}:wrong-site").into();
    assert!(bootstrap.restore_native(serde_json::from_value(save)?).is_err());
    Ok(())
}
