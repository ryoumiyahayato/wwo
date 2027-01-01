// Snapshot of today's actual issue and staffed positions. These records
// certify deployment only. No inference of a shot from a roster or order.
use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn army_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !["service_rifles","quick_firing_field_guns","heavy_howitzers","field_fortification",
            "open_order_tactics","heavy_machine_guns","mortars","positional_defence","defence_in_depth",
            "artillery_spotting","infantry_artillery_coordination","bridging_engineers"]
            .into_iter().chain(sections::SPECIAL).chain([rearm::SEMI,rearm::ASSAULT]).any(|t|out.has(t)) {return;}
        let day=self.clock.current_day();
        for (id,a) in &self.armies.units {
            if a.government!=owner || !self.home_commands_army(a) || a.strength==0
                || a.ordnance.last_day!=Some(day) || self.army_unavailable_for_land(id)
                || !self.military_counter_public(a) {continue;}
            let (rifles,guns)=a.equipped_personnel();
            let mut installed=|topic:&str,quantity:u64,measure:&str|{
                if quantity>0 && out.has(topic) {
                    out.installed(topic,day,id,format!("在编核点 · {quantity}{measure}"));
                }
            };
            installed("service_rifles",rifles,"名持制式枪人员");
            installed(rearm::SEMI,a.rapid_strength(day),"名已换半自动步枪人员");
            installed(rearm::ASSAULT,a.assault_strength(day),if a.has_assault_packet() {"名突击步枪手，备专弹一包"}else{"名突击步枪手，待领专弹"});
            installed("quick_firing_field_guns",guns,"个制式炮位");
            for (topic,issued) in sections::SPECIAL.into_iter().zip(a.section_strength()) {
                installed(topic,issued,"名实领专械人员");
            }
            let f=self.field_defense(id,a);
            installed("heavy_howitzers",f.heavy,"组重炮");
            installed("field_fortification",f.sheltered,"基点有掩体兵力");
            installed("open_order_tactics",f.dispersed,"基点散兵部署");
            installed("positional_defence",f.linked,"组接通前沿阵地");
            installed("defence_in_depth",f.reserve,"名纵深预备人员");
            // The same crews can choose only one role per volley. Their
            // availability alone does not establish a fire mission.
            for (topic,assigned) in [("heavy_machine_guns",f.machine_guns),("mortars",f.mortars),
                ("artillery_spotting",f.spotting),("infantry_artillery_coordination",f.coordination)] {
                if assigned {installed(topic,f.teams,"组共用支援班");}
            }
            if self.trained_bridge_crew(id,day+1).is_some() {
                installed("bridging_engineers",6,"名完成两班桥训的工兵");
            }
        }
        if out.has("bridging_engineers") {
            let bills=self.bridge_receipts().collect::<BTreeSet<_>>();
            for (&booking,t) in &self.armies.troop_transits {
                let Some((id,issuer,_,members))=t.assignment() else {continue};
                if issuer!=owner || !self.transport.moving(booking) {continue;}
                let batch=format!("bridge-party:{booking}");
                let fare=format!("transport:fare:{booking}");
                if !self.ledger.has_payment_batch(&batch) || self.ledger.disputed(&fare)
                    || ["steel","lumber","machinery"].iter().any(|g|{
                        let bill=format!("{batch}:{g}");
                        !bills.contains(&bill) || self.ledger.disputed(&bill)
                            || self.ledger.payment_party(&bill,true)!=Some(owner)
                    }) {continue;}
                if let Some(minute)=self.ledger.payment_minute(&fare) {
                    out.installed("bridging_engineers",minute/crate::formal_clock::MINUTES_PER_DAY,
                        id,format!("临时桥材已付 · 增援票 {booking} · {members} 人在途"));
                }
            }
        }
    }
}
