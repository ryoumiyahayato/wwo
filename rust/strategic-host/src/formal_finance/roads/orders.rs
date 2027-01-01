use super::*;

impl InitialWorld {
    pub(super) fn road_name(&self,s:&Site)->String {
        let [a,b]=s.ends.each_ref().map(|p|self.transport.network().node_label(p).unwrap_or(p));
        format!("{a}—{b} · {:.2}公里",f64::from(s.metres)/1000.)
    }
    // A camera at the inspection endpoint can record the new work the
    // following day. Keep settled grades separate even after resurfacing.
    pub(in crate::formal_bootstrap) fn road_opening_report(&self,place:&str,day:i64,source:Option<&str>,clean:bool)->Vec<(String,String)> {
        let mut rows=Vec::new();
        for (key,works) in &self.finance.roads.contracts{
            for w in works.iter().filter(|w|w.shifts.last().is_some_and(|s|s.day==day-1)){
                let receipt=format!("{}:wage",invoice(key,w.grade,day-1));
                if source.is_some_and(|s|s!=receipt){continue;}
                let Some(site)=self.road_sites().get(key) else{continue};
                if site.ends.get(w.at).is_none_or(|p|p!=place) || !w.finished(site)
                    || clean && !w.clean(&self.ledger,key){continue;}
                rows.push((receipt,format!("第{}日 · {} · {}验收，实付{}工时。第{}日摄于验收端。",
                    day-1,self.road_name(site),LABEL[usize::from(w.grade-1)],w.hours,day)));
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn road_shift_scenes(&self,place:&str,day:i64,source:Option<&str>)->Vec<(String,String)>{
        let mut scenes=Vec::new();
        for (key,works) in &self.finance.roads.contracts{
            for w in works{
                let Some(s)=w.shifts.iter().find(|s|s.day==day-1) else{continue};
                let wage=format!("{}:wage",invoice(key,w.grade,s.day));
                if source.is_some_and(|k|k!=wage){continue;}
                let Some(site)=self.road_sites().get(key) else{continue};
                if site.ends.get(w.at).is_none_or(|p|p!=place) || s.hours<8
                    || w.finished(site) && w.shifts.last().is_some_and(|last|last.day==s.day)
                    || source.is_none() && (!w.clean(&self.ledger,key) || w.finished(site)){continue;}
                scenes.push((wage,format!("第{}日 · {} · {}在建，当班实付{}工时",s.day,self.road_name(site),LABEL[usize::from(w.grade-1)],s.hours)));
            }
        }
        scenes
    }
    pub fn road_site_report(&self,district:AdminId)->Vec<String> {
        self.finance.roads.contracts.iter().filter_map(|(key,rows)|{
            let site=self.road_sites().get(key)?;
            if !site.crosses.contains(&district) {return None;}
            let w=rows.last()?;
            let state=if w.finished(site) {"已验收"} else if self.road_owner(site)!=Some(&w.owner) {"权属待定，停工"}
                else if self.player_directs(&w.owner) && !self.finance.roads.orders.contains_key(key) {"待签"} else {"在建"};
            Some(format!("{} · {}{} · 实付{}／{}工时",self.road_name(site),LABEL[usize::from(w.grade-1)],state,w.hours,required(site,w.grade)))
        }).collect()
    }
    pub(in crate::formal_bootstrap) fn road_choices(&self,gov:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        if !self.player_directs(gov) {return rows;}
        if let Some(issue)=self.road_source_issue() {rows.push((String::new(),issue.into()));}
        else if self.road_sites().is_empty() {rows.push((String::new(),"没有全程陆路可接入正式站点".into()));}
        let b=&self.finance.roads;
        let now=self.clock.current_day();
        for (key,o) in &b.orders {
            if o.owner==gov {
                rows.push((format!("stop:{key}"),format!("暂停{} · 每日限{} · 至第{}日 · 已付进度保留",
                    self.road_name(&self.road_sites()[key]),self.organization_currency(gov).amount(o.limit),o.issued+28)));
            }
        }
        self.bridge_choices(gov,&mut rows);
        if self.public_works_authorized(gov,Some(&self.player)) {
            for site in self.road_sites().values().filter(|s|self.road_owner(s)==Some(gov)) {
                if site.span_mm.is_some() && self.bridge_for_road(site,gov,now).is_none() {continue;}
                let name=self.road_name(site);
                let source=&site.source;
                if let Some(w)=b.last(source) {
                    let grade=usize::from(w.grade-1);
                    let status=if w.finished(site) {if self.road_operating(site) {"已通车"} else {"已验收，通行受限"}}
                        else if !w.clean(&self.ledger,source) {"付款争议"} else {"未验收"};
                    rows.push((String::new(),format!("{name} · {}{status} · 已付{}／{}工时",LABEL[grade],w.hours,required(site,w.grade))));
                }
                if b.orders.contains_key(source) || b.grade(site)>3 {continue;}
                let mut quoted=false;
                for at in 0..2 {
                    let Some(q)=self.road_bid(site,gov,at,now+1,64) else{continue};
                    let grade=q.work.grade;
                    let scope=if q.work.hours+8==required(site,grade) {"独立验收"} else {"施工"};
                    let tie=q.work.tie.as_ref().map(|k|format!(" · 衔接{}",self.road_name(&self.road_sites()[k]))).unwrap_or_default();
                    let at_name=self.transport.network().node_label(&site.ends[at]).unwrap_or(&site.ends[at]);
                    rows.push((format!("{}:{grade}:{at}:{source}",q.total),format!(
                        "签{} · {name}{tie} · {at_name}开工 · 下班{scope}{}工时，工价{}／时 · 木材、机械、水泥及工资每日限{} · 28日有效",
                        LABEL[usize::from(grade-1)],q.shift.hours,self.organization_currency(gov).amount(q.shift.rate),
                        self.organization_currency(gov).amount(q.total))));
                    quoted=true;
                }
                if !quoted && !b.contracts.contains_key(source) {
                    rows.push((String::new(),format!("{name} · 土路待本地工价、工料、执行名额或预算")));
                }
            }
        }
        for (key,label) in self.road_maintenance_choices(gov) {
            rows.push((if key.is_empty(){key}else{format!("care:{key}")},label));
        }
        if !rows.is_empty() {
            rows.insert(0,(String::new(),"公路工程 · 模拟时速及双向共享载位依次为土路8公里／16、干线12公里／24、铺装15公里／32。按当地降水估计湿月，未铺装降至6、9公里。载位不代表桥梁吨位，本单不含桥。".into()));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn sign_road(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.is_empty() || !self.road_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("道路工令已变"));}
        if let Some(k)=key.strip_prefix("care:") {return self.order_road_maintenance(owner,k);}
        if let Some(k)=key.strip_prefix("river:") {return self.sign_bridge(owner,k);}
        if let Some(s)=key.strip_prefix("stop:") {self.finance.roads.orders.remove(s);return Ok(());}
        let mut p=key.splitn(4,':');
        let limit=p.next().unwrap().parse().unwrap();
        let grade=p.next().unwrap().parse().unwrap();
        let at=p.next().unwrap().parse().unwrap();
        self.finance.roads.orders.insert(p.next().unwrap().into(),Order{owner:owner.into(),issued:self.clock.current_day(),limit,grade,at});
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn road_adoption(&self,gov:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.bridge_adoption(gov,out);
        for (id,grade) in [(LINK,2),(PAVE,3)] {
            if !out.has(id) {continue;}
            for (k,o) in &self.finance.roads.orders {
                if o.owner==gov && o.grade==grade {out.signed(id,o.issued,&self.road_name(&self.road_sites()[k]),"已签道路工令");}
            }
            for (k,v) in &self.finance.roads.contracts {
                let Some(w)=v.iter().find(|w|w.owner==gov && w.grade==grade) else{continue};
                let site=&self.road_sites()[k];
                if !w.clean(&self.ledger,k) {continue;}
                if w.finished(site) {
                    out.installed(id,w.shifts.last().unwrap().day,&self.road_name(site),"道路已验收");
                } else {
                    out.signed(id,w.shifts[0].day,&self.road_name(site),"工料已付，待完工验收");
                }
            }
        }
    }
}
