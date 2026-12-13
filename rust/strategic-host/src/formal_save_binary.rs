//! Binary v2 for the serde value model used by native snapshots. Slot-local
//! symbol and field-layout IDs are allocated in traversal order. No table is
//! iterated to produce output. Legacy Variant maps retain their pair order.
use super::{invalid, Value};
use std::{collections::HashMap, io};

const MAGIC: &[u8] = b"WWOB\x02";
const NULL: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;
const POSITIVE: u8 = 3;
const NEGATIVE: u8 = 4;
const REAL: u8 = 5;
const STRING: u8 = 6;
const ARRAY: u8 = 7;
const OBJECT: u8 = 8;
const VARIANT_MAP: u8 = 9;
const VARIANT_INT: u8 = 10;
const FIXED_COUNTS: u8 = 11;
const BARS: u8 = 12;
const VARIANT_FLOAT: u8 = 13;
const EMPTY_SLOTS: u8 = 14;
const COUNTS: u8 = 15;
const RECEIPT: u8 = 16;
const POOL_DEATHS: u8 = 17;
const DIRECTED_LEG: u8 = 18;
const REVERSE_LEG: u8 = 19;
const POSTING: [&str; 9] = [
    "transaction_id",
    "from_account_id",
    "to_account_id",
    "denomination",
    "amount",
    "effective_minute",
    "kind",
    "reference_id",
    "basis",
];
const BASIS: &str = "GENERATED_SIMULATION_ASSUMPTION";
const SMALL: u8 = 32;
const DEPTH: usize = 128;

fn malformed() -> io::Error {
    invalid("invalid binary native save")
}

pub(crate) fn encode(snapshot: &Value) -> io::Result<Vec<u8>> {
    let mut writer = Encoder {
        bytes: MAGIC.to_vec(),
        ..Default::default()
    };
    writer.value(snapshot, DEPTH)?;
    Ok(writer.bytes)
}

#[derive(Default)]
struct Encoder<'a> {
    bytes: Vec<u8>,
    symbols: HashMap<&'a str, usize>,
    layouts: HashMap<Vec<&'a str>, usize>,
}

impl<'a> Encoder<'a> {
    fn number(&mut self, mut n: u64) {
        while n >= 128 {
            self.bytes.push(n as u8 | 128);
            n >>= 7;
        }
        self.bytes.push(n as u8);
    }

    // An index equal to the next free index introduces a definition.
    fn symbol(&mut self, s: &'a str) {
        let next = self.symbols.len();
        let id = *self.symbols.entry(s).or_insert(next);
        self.number(id as u64);
        if id == next {
            // Structured IDs share their namespace, catalogue components
            // and numeric ordinals even when the full transaction ID is new.
            if s.contains(':') {
                self.number(2 * s.split(':').count() as u64 + 1);
                for part in s.split(':') {
                    if let Ok(n) = part.parse::<u64>() {
                        if n < u64::MAX && n.to_string() == part {
                            self.number(n + 1);
                            continue;
                        }
                    }
                    self.number(0);
                    self.symbol(part);
                }
            } else {
                self.number(2 * s.len() as u64);
                self.bytes.extend_from_slice(s.as_bytes());
            }
        }
    }

    fn layout(&mut self, names: Vec<&'a str>) {
        if let Some(&id) = self.layouts.get(&names) {
            self.number(id as u64);
            return;
        }
        let next = self.layouts.len();
        self.number(next as u64);
        self.number(names.len() as u64);
        for &key in &names {
            self.symbol(key);
        }
        self.layouts.insert(names, next);
    }

    // A trade row is [catalogue index, [first, open, volume, optional OHLC]].
    // A price is in millionths of a centime; zero is the escape for
    // binary64. Only use a scaled integer if the inverse is bit-exact.
    fn price(&mut self, value: &Value) -> Option<()> {
        if !value.is_f64() {
            return None;
        }
        let n = value.as_f64()?;
        let micro = (n * 1_000_000.).round() as u32;
        if micro > 0 && micro as f64 / 1_000_000. == n {
            self.bytes.extend(micro.to_le_bytes());
        } else {
            self.bytes.extend(0u32.to_le_bytes());
            self.bytes.extend(n.to_le_bytes());
        }
        Some(())
    }

    fn bars(&mut self, items: &[Value]) -> Option<()> {
        if items.is_empty() {
            return None;
        }
        let mut next = 0;
        self.bytes.push(BARS);
        self.number(items.len() as u64);
        for row in items {
            let [index, bar] = row.as_array()?.as_slice() else {
                return None;
            };
            let [first, open, volume, rest] = bar.as_array()?.as_slice() else {
                return None;
            };
            let lots = volume.as_f64()?;
            if !volume.is_f64() || lots <= 0. {
                return None;
            }
            let milli = (lots * 1000.).round() as u64;
            let exact = milli as f64 / 1000. == lots;
            let mut last = None;
            let mut same = false;
            if !rest.is_null() {
                let [seq, high, low, close] = rest.as_array()?.as_slice() else {
                    return None;
                };
                same = [high, low, close].iter().all(|&n| n == open);
                last = Some((seq.as_u64()?, [high, low, close]));
            }
            let flags = u64::from(!exact)
                + if same {
                    2
                } else if last.is_some() {
                    4
                } else {
                    0
                };
            let slot = index.as_u64()?;
            self.number(slot.checked_sub(next)?.checked_mul(8)? + flags);
            next = slot.checked_add(1)?;
            self.number(first.as_u64()?);
            self.price(open)?;
            if exact {
                self.number(milli);
            } else {
                self.bytes.extend(lots.to_le_bytes());
            }
            if let Some((seq, prices)) = last {
                self.number(seq);
                if !same {
                    for n in prices {
                        self.price(n)?;
                    }
                }
            }
        }
        Some(())
    }

    fn value(&mut self, v: &'a Value, depth: usize) -> io::Result<()> {
        let child = depth.checked_sub(1).ok_or_else(malformed)?;
        match v {
            Value::Null => self.bytes.push(NULL),
            Value::Bool(b) => self.bytes.push(if *b { TRUE } else { FALSE }),
            Value::Number(n) => {
                if let Some(u) = n.as_u64() {
                    if u <= u64::from(u8::MAX - SMALL) {
                        self.bytes.push(SMALL + u as u8);
                    } else {
                        self.bytes.push(POSITIVE);
                        self.number(u);
                    }
                } else if let Some(i) = n.as_i64() {
                    self.bytes.push(NEGATIVE);
                    self.number(!i as u64);
                } else {
                    self.bytes.push(REAL);
                    self.bytes
                        .extend_from_slice(&n.as_f64().ok_or_else(malformed)?.to_le_bytes());
                }
            }
            Value::String(s) => {
                self.bytes.push(STRING);
                self.symbol(s);
            }
            Value::Object(map) => {
                // Ordinary demographic postings have a versioned cohort
                // index (0 on disk reserves the unclassified pool).
                if map.len() == 2 {
                    if let (Some(minute), Some(change)) = (v["minute"].as_u64(), v["change"].as_object()) {
                        let row = &v["change"];
                        if change.len() == 4 && row["kind"] == "anonymous_deaths" && change.contains_key("cohort") {
                            if let (Some(unit), Some(count)) = (row["unit"].as_str(), row["members"].as_u64()) {
                                let idx = if row["cohort"].is_null() {
                                    Some(0)
                                } else {
                                    row["cohort"].as_u64().and_then(|n| n.checked_add(1))
                                };
                                if let Some(idx) = idx {
                                    self.bytes.push(POOL_DEATHS);
                                    self.symbol(unit);
                                    self.number(idx);
                                    self.number(count);
                                    self.number(minute);
                                    return Ok(());
                                }
                            }
                        }
                    }
                }
                self.bytes.push(OBJECT);
                self.layout(map.keys().map(String::as_str).collect());
                for field in map.values() {
                    self.value(field, child)?;
                }
            }
            // A pool has exactly 126 ages. Omit empty bit planes, never
            // allocate year records. Precision depends on counts, not dates.
            Value::Array(items) if items.len() == 126 && items.iter().all(Value::is_u64) => {
                let mut planes = [0u128; 64];
                let mut used = 0u64;
                for (age, n) in items.iter().enumerate() {
                    let mut bits = n.as_u64().unwrap();
                    used |= bits;
                    while bits != 0 {
                        planes[bits.trailing_zeros() as usize] |= 1u128 << age;
                        bits &= bits - 1;
                    }
                }
                self.bytes.push(FIXED_COUNTS);
                self.number(used);
                for plane in planes.into_iter().filter(|&p| p != 0) {
                    self.bytes.extend(plane.to_le_bytes());
                }
            }
            Value::Array(items) if items.len() == 3 && items.iter().all(Value::is_u64) => {
                self.bytes.push(COUNTS);
                let mut mask = 0;
                for (i, n) in items.iter().enumerate() {
                    if n.as_u64() != Some(0) {
                        mask |= 1 << i;
                    }
                }
                self.bytes.push(mask);
                for n in items.iter().filter_map(Value::as_u64).filter(|&v| v != 0) {
                    self.number(n);
                }
            }
            Value::Array(items) if items.len() > 2 && items.iter().all(Value::is_null) => {
                self.bytes.push(EMPTY_SLOTS);
                self.number(items.len() as u64);
            }
            Value::Array(items) => {
                if items.first().is_some_and(|v| v[0].is_u64() && v[1].is_array()) {
                    let before = self.bytes.len();
                    if self.bars(items).is_some() {
                        return Ok(());
                    }
                    self.bytes.truncate(before);
                }
                if items.len() == 3 && items[0] == "variant_bytes" && items[1] == 3 {
                    if let Ok(n) = super::number(v) {
                        if crate::legacy_variant::encode_number(n) == *v {
                            self.bytes.push(VARIANT_FLOAT);
                            self.bytes.extend(n.to_le_bytes());
                            return Ok(());
                        }
                    }
                }
                if let [Value::String(tag), payload] = items.as_slice() {
                    if let Value::Bool(reverse) = payload {
                        self.bytes.push(if *reverse { REVERSE_LEG } else { DIRECTED_LEG });
                        self.symbol(tag);
                        return Ok(());
                    }
                    if let ("int", Value::String(s)) = (tag.as_str(), payload) {
                        if let Ok(i) = s.parse::<i64>() {
                            if i.to_string() == *s {
                                self.bytes.push(VARIANT_INT);
                                self.number(((i << 1) ^ (i >> 63)) as u64);
                                return Ok(());
                            }
                        }
                    }
                    if let ("map", Value::Array(pairs)) = (tag.as_str(), payload) {
                        // The normal settlement window has fixed denomination
                        // and basis. Exceptional rows use the general schema.
                        if pairs.len() == POSTING.len()
                            && pairs
                                .iter()
                                .zip(POSTING)
                                .all(|(p, key)| p.as_array().is_some_and(|a| a.len() == 2 && a[0] == key))
                            && pairs[3][1] == super::CURRENCY
                            && pairs[8][1] == BASIS
                            && [0, 1, 2, 6, 7].iter().all(|&i: &usize| pairs[i][1].is_string())
                        {
                            self.bytes.push(RECEIPT);
                            for i in [0, 1, 2, 6, 7] {
                                self.symbol(pairs[i][1].as_str().unwrap());
                            }
                            self.value(&pairs[4][1], child)?;
                            self.value(&pairs[5][1], child)?;
                            return Ok(());
                        }
                        if pairs
                            .iter()
                            .all(|p| p.as_array().is_some_and(|a| a.len() == 2 && a[0].is_string()))
                        {
                            self.bytes.push(VARIANT_MAP);
                            self.layout(pairs.iter().map(|p| p[0].as_str().unwrap()).collect());
                            for pair in pairs {
                                self.value(&pair[1], child)?;
                            }
                            return Ok(());
                        }
                    }
                }
                self.bytes.push(ARRAY);
                self.number(items.len() as u64);
                for item in items {
                    self.value(item, child)?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn decode(bytes: &[u8], budget: u64) -> io::Result<Value> {
    let mut reader = Decoder {
        input: bytes.strip_prefix(MAGIC).ok_or_else(malformed)?,
        budget,
        symbols: Vec::new(),
        layouts: Vec::new(),
    };
    let value = reader.value(DEPTH)?;
    if !reader.input.is_empty() {
        return Err(invalid("trailing data after binary native save"));
    }
    Ok(value)
}

struct Decoder<'a> {
    input: &'a [u8],
    budget: u64,
    symbols: Vec<String>,
    layouts: Vec<Vec<usize>>,
}

impl<'a> Decoder<'a> {
    // Bound both physical input and repeated symbols. Never reserve a buffer
    // from an untrusted count before consuming the corresponding input.
    fn charge(&mut self, bytes: usize) -> io::Result<()> {
        self.budget = self
            .budget
            .checked_sub(bytes as u64)
            .ok_or_else(|| invalid("binary native save exceeds value limit"))?;
        Ok(())
    }

    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (data, rest) = self.input.split_at_checked(n).ok_or_else(malformed)?;
        self.input = rest;
        Ok(data)
    }

    fn number(&mut self) -> io::Result<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let b = self.take(1)?[0];
            if shift == 63 && b > 1 || shift > 0 && b == 0 {
                return Err(malformed());
            }
            n |= u64::from(b & 127) << shift;
            if b < 128 {
                return Ok(n);
            }
        }
        Err(malformed())
    }

    fn index(&mut self) -> io::Result<usize> {
        usize::try_from(self.number()?).map_err(|_| malformed())
    }

    fn symbol(&mut self, component: bool) -> io::Result<usize> {
        let id = self.index()?;
        if id == self.symbols.len() {
            let code = self.index()?;
            let size = code >> 1;
            if code & 1 == 0 {
                self.charge(size)?;
                let s = std::str::from_utf8(self.take(size)?).map_err(|_| malformed())?;
                self.symbols.push(s.to_owned());
            } else {
                if component || size < 2 {
                    return Err(malformed());
                }
                self.symbols.push(String::new());
                let mut s = String::new();
                for i in 0..size {
                    if i > 0 {
                        s.push(':');
                    }
                    let n = self.number()?;
                    if n > 0 {
                        self.charge(21)?;
                        s.push_str(&(n - 1).to_string());
                    } else {
                        let part = self.symbol(true)?;
                        if part == id || self.symbols[part].contains(':') {
                            return Err(malformed());
                        }
                        self.charge(self.symbols[part].len() + 1)?;
                        s.push_str(&self.symbols[part]);
                    }
                }
                self.symbols[id] = s;
            }
        }
        if id >= self.symbols.len() {
            return Err(malformed());
        }
        Ok(id)
    }

    fn layout(&mut self) -> io::Result<usize> {
        let id = self.index()?;
        if id == self.layouts.len() {
            let n = self.index()?;
            let mut keys = Vec::new();
            for _ in 0..n {
                keys.push(self.symbol(false)?);
            }
            self.layouts.push(keys);
        }
        self.layouts.get(id).ok_or_else(malformed)?;
        Ok(id)
    }

    fn price(&mut self) -> io::Result<f64> {
        let micro = u32::from_le_bytes(self.take(4)?.try_into().unwrap());
        if micro > 0 {
            return Ok(f64::from(micro) / 1_000_000.);
        }
        let n = f64::from_le_bytes(self.take(8)?.try_into().unwrap());
        if !n.is_finite() {
            return Err(malformed());
        }
        Ok(n)
    }

    fn value(&mut self, depth: usize) -> io::Result<Value> {
        let child = depth.checked_sub(1).ok_or_else(malformed)?;
        self.charge(1)?;
        let tag = self.take(1)?[0];
        Ok(match tag {
            NULL => Value::Null,
            TRUE | FALSE => Value::Bool(tag == TRUE),
            SMALL..=255 => Value::from(tag - SMALL),
            POSITIVE => Value::from(self.number()?),
            NEGATIVE => Value::from(!i64::try_from(self.number()?).map_err(|_| malformed())?),
            REAL => {
                let f = f64::from_le_bytes(self.take(8)?.try_into().unwrap());
                Value::Number(serde_json::Number::from_f64(f).ok_or_else(malformed)?)
            }
            STRING => {
                let id = self.symbol(false)?;
                self.charge(self.symbols[id].len())?;
                Value::String(self.symbols[id].clone())
            }
            VARIANT_FLOAT => {
                let n = f64::from_le_bytes(self.take(8)?.try_into().unwrap());
                if !n.is_finite() {
                    return Err(malformed());
                }
                crate::legacy_variant::encode_number(n)
            }
            EMPTY_SLOTS => {
                let n = self.index()?;
                if n > 65536 {
                    return Err(malformed());
                }
                self.charge(n)?;
                Value::Array(vec![Value::Null; n])
            }
            COUNTS => {
                let mask = self.take(1)?[0];
                if mask > 7 {
                    return Err(malformed());
                }
                let mut amounts = [0u64; 3];
                for (i, n) in amounts.iter_mut().enumerate() {
                    if mask & (1 << i) != 0 {
                        *n = self.number()?;
                    }
                }
                Value::Array(amounts.map(Value::from).into())
            }
            FIXED_COUNTS => {
                self.charge(126 * 8)?;
                let mut values = [0u64; 126];
                let mut used = self.number()?;
                while used != 0 {
                    let mut plane = u128::from_le_bytes(self.take(16)?.try_into().unwrap());
                    if plane >> 126 != 0 || plane == 0 {
                        return Err(malformed());
                    }
                    while plane != 0 {
                        values[plane.trailing_zeros() as usize] |= 1 << used.trailing_zeros();
                        plane &= plane - 1;
                    }
                    used &= used - 1;
                }
                Value::Array(values.map(Value::from).into())
            }
            BARS => {
                let mut next = 0u64;
                let n = self.index()?;
                let mut rows = Vec::new();
                for _ in 0..n {
                    self.charge(32)?;
                    let key = self.number()?;
                    let first = self.number()?;
                    let slot = next.checked_add(key >> 3).ok_or_else(malformed)?;
                    next = slot.checked_add(1).ok_or_else(malformed)?;
                    let open = self.price()?;
                    let volume = if key & 1 == 0 {
                        self.number()? as f64 / 1000.
                    } else {
                        f64::from_le_bytes(self.take(8)?.try_into().unwrap())
                    };
                    if !volume.is_finite() {
                        return Err(malformed());
                    }
                    let tail = match key & 6 {
                        0 => Value::Null,
                        2 => Value::Array(vec![self.number()?.into(), open.into(), open.into(), open.into()]),
                        4 => Value::Array(vec![
                            self.number()?.into(),
                            self.price()?.into(),
                            self.price()?.into(),
                            self.price()?.into(),
                        ]),
                        _ => return Err(malformed()),
                    };
                    rows.push(Value::Array(vec![
                        slot.into(),
                        Value::Array(vec![first.into(), open.into(), volume.into(), tail]),
                    ]));
                }
                Value::Array(rows)
            }
            ARRAY => {
                let n = self.index()?;
                let mut items = Vec::new();
                for _ in 0..n {
                    items.push(self.value(child)?);
                }
                Value::Array(items)
            }
            POOL_DEATHS => {
                let id = self.symbol(false)?;
                self.charge(96 + self.symbols[id].len())?;
                let cohort = self.number()?.checked_sub(1);
                let count = self.number()?;
                let minute = self.number()?;
                serde_json::json!({"minute":minute, "change":{"kind":"anonymous_deaths",
                    "unit":self.symbols[id],"cohort":cohort, "members":count}})
            }
            DIRECTED_LEG | REVERSE_LEG => {
                let i = self.symbol(false)?;
                self.charge(self.symbols[i].len())?;
                Value::Array(vec![
                    Value::String(self.symbols[i].clone()),
                    Value::Bool(tag != DIRECTED_LEG),
                ])
            }
            RECEIPT => {
                self.charge(210)?;
                let mut fields = [const { Value::Null }; 9];
                for i in [0, 1, 2, 6, 7] {
                    let id = self.symbol(false)?;
                    self.charge(self.symbols[id].len())?;
                    fields[i] = Value::String(self.symbols[id].clone());
                }
                fields[3] = Value::from(super::CURRENCY);
                fields[8] = Value::from(BASIS);
                fields[4] = self.value(child)?;
                fields[5] = self.value(child)?;
                let pairs = POSTING
                    .into_iter()
                    .zip(fields)
                    .map(|(k, v)| Value::Array(vec![k.into(), v]))
                    .collect();
                Value::Array(vec!["map".into(), Value::Array(pairs)])
            }
            OBJECT | VARIANT_MAP => {
                let id = self.layout()?;
                let mut map = serde_json::Map::new();
                let mut pairs = Vec::new();
                for i in 0..self.layouts[id].len() {
                    let key = self.layouts[id][i];
                    self.charge(self.symbols[key].len())?;
                    let field = self.value(child)?;
                    let key = self.symbols[key].as_str();
                    if tag == VARIANT_MAP {
                        pairs.push(Value::Array(vec![Value::from(key), field]));
                    } else if map.insert(key.to_owned(), field).is_some() {
                        return Err(malformed());
                    }
                }
                if tag == OBJECT {
                    Value::Object(map)
                } else {
                    Value::Array(vec![Value::from("map"), Value::Array(pairs)])
                }
            }
            VARIANT_INT => {
                let n = self.number()?;
                super::typed_int((n >> 1) as i64 ^ -((n & 1) as i64))
            }
            _ => return Err(malformed()),
        })
    }
}
