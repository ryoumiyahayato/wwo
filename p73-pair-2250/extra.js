const fs=require("node:fs"),base='D:/programs/WWO/',out=base+'p73-pair-2250/',hash=v=>require("node:crypto").createHash("sha256").update(v).digest("hex");
for(const tag of ['a','j']){
 if(fs.existsSync(out+tag+'.log') && fs.readFileSync(out+tag+'.log','utf8').includes('START'))continue;
 const root=base+'wwo-p73-pair2250-'+tag+'/rust/strategic-host/src/';
 let files=['formal_ledger.rs'];if(tag==='j')files.push('formal_macro/local.rs');
 for(const file of files){
 const target=root+file,orig=fs.readFileSync(target,'utf8');
 const replacement=file==='formal_ledger.rs'?orig.replace('r.from.contains("firm:")||r.to.contains("firm:")','r.id.contains("plant:")||r.from.contains("firm:")||r.to.contains("firm:")').replace('day==1 && v.id.contains("firm:")','day==1 && (v.id.contains("plant:") || v.id.contains("firm:"))'):orig.replace('                reorder = reorder_room(needed, available, self.sales, prior, wages);',s=>s+(orig.includes('\r\n')?'\r\n':'\n')+'                #[cfg(test)] if self.unit=="cshapes_gw_850" { eprintln!("PTRACE REQUEST needed={needed} available={available} sales={} prior={prior} wages={wages} requested={reorder}",self.sales); }');
 if(orig!==replacement){fs.writeFileSync(target,replacement);console.log(tag,file,hash(orig),hash(replacement));}
}
}
