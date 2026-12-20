use super::*;

fn market() -> Settlement {
    Settlement { buyer_cash: 25, reserved: 5, listings: BTreeMap::from([("steel".into(), Listing {available:10,price:3,seller_cash:2})]), ..Default::default() }
}
#[test] fn ninety_five_unique_roots() { assert_eq!(diet::REGIONAL_DIETS.len(),95); assert!(diet::REGIONAL_DIETS.windows(2).all(|a|a[0].0<a[1].0)); }
#[test] fn all_recipe_goods_are_canonical() { assert_eq!(catalogue::IDS.len(), 67); for id in diet::STAPLES.into_iter().chain(diet::COMPANIONS).chain(Housing::default().annual().into_keys()).chain(ServiceLoad::default().review().map(|x|x.0)){ assert!(standard_good(id),"{id}"); } }
#[test] fn food_energy_conserved() { for (r,_) in diet::REGIONAL_DIETS { for urban in [true,false] { assert_eq!(diet::regional_diet(r,urban).unwrap().staple_share.into_iter().map(u32::from).sum::<u32>(),10_000); }} }
#[test] fn food_is_root_specific() { assert_eq!(diet::regional_diet("ecuador_1900",true).unwrap().profile, "AndeanHighlands"); assert!(diet::regional_diet("qing_empire",true).is_none()); }
#[test] fn rural_reallocates_to_flour() {let a=diet::regional_diet("ecuador_1900",true).unwrap().staple_share;let b=diet::regional_diet("ecuador_1900",false).unwrap().staple_share;assert_eq!(a[0]-b[0],120);assert_eq!(b[1]-a[1],120); assert_eq!(a[2..],b[2..]);}
#[test] fn rural_and_urban_material_coefficients() {let a=Housing{rural:2,urban:3}.annual();assert_eq!([a["timber"],a["lumber"],a["cement"],a["glass"],a["steel"]],[19000,16000,16000,1360,2800]);}
#[test] fn service_formulas() {let q=ServiceLoad{personnel:80,fleet_tonnes:400,rail_km:100,ports:2,towns:4}.review();assert_eq!(q.map(|x|x.1),[100,10,800,200,500,500,5,1,1]);}
#[test] fn protected_cash_is_not_spendable() {assert_eq!(procurement_budget(200,150,140,5,11,300,0),0);}
#[test] fn paid_outflows_reduce_review_ceiling() {assert_eq!(procurement_budget(100,100,0,0,0,90,12),18);}
#[test] fn payment_and_goods_conserved() {let mut m=market();assert_eq!(m.settle(1,100,&[("steel",9)]),Ok(18));assert_eq!(m.buyer_cash+m.listings["steel"].seller_cash,27);assert_eq!(m.consumed["steel"]+m.listings["steel"].available,10); assert_eq!(m.buyer_cash,7);}
#[test] fn prior_review_cannot_replay() {let mut m=market();m.settle(1,100,&[("steel",2)]).unwrap();let before=m.clone();assert_eq!(m.settle(1,100,&[("steel",2)]),Err(Error::Replay));assert_eq!(m,before);}
#[test] fn overflow_aborts_without_mutating() {let mut m=market();m.listings.get_mut("steel").unwrap().seller_cash=u64::MAX;let before=m.clone();assert_eq!(m.settle(1,100,&[("steel",1)]),Err(Error::Overflow));assert_eq!(m,before);}
#[test] fn invalid_or_duplicate_ids_fail_before_payment() {let mut m=market();let before=m.clone();assert_eq!(m.settle(1,100,&[("steel",1),("steel",1)]),Err(Error::InvalidInput));assert_eq!(m.settle(1,100,&[("fake",1)]),Err(Error::InvalidInput));assert_eq!(m,before);}
#[test] fn no_stock_no_charge_no_replay_cursor() {let mut m=market();m.listings.get_mut("steel").unwrap().available=0;let before=m.clone();assert_eq!(m.settle(1,100,&[("steel",1)]),Ok(0));assert_eq!(m,before);}
