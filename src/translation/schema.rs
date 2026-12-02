
use super::v1_16_5::io::{self as wire, R};
use crate::protocol::{nbt, write_varint};
use anyhow::{anyhow, bail, ensure, Context, Result};
use bytes::{BufMut, BytesMut};
use serde_json::Value as J;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Void,
    Bool(bool),
    Int(i64),
    F32(f32),
    F64(f64),
    Str(String),
    Bytes(Vec<u8>),
    Uuid([u8; 16]),
    Nbt(Option<nbt::Tag>),
    Arr(Vec<V>),
    Opt(Option<Box<V>>),
    Obj(Vec<(String, V)>),
}

impl V {
    pub fn get(&self, key: &str) -> Option<&V> {
        match self {
            V::Obj(f) => f.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        match self {
            V::Obj(f) => f.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn set(&mut self, key: &str, value: V) {
        if let V::Obj(f) = self {
            if let Some(slot) = f.iter_mut().find(|(k, _)| k == key) {
                slot.1 = value;
            } else {
                f.push((key.to_owned(), value));
            }
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<V> {
        if let V::Obj(f) = self {
            let i = f.iter().position(|(k, _)| k == key)?;
            return Some(f.remove(i).1);
        }
        None
    }
    pub fn int(&self) -> Option<i64> {
        match self {
            V::Int(i) => Some(*i),
            V::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            V::Str(s) => Some(s),
            _ => None,
        }
    }
    fn key(&self) -> String {
        match self {
            V::Bool(b) => b.to_string(),
            V::Int(i) => i.to_string(),
            V::Str(s) => s.clone(),
            _ => String::new(),
        }
    }
}

pub type Hook<'h> = &'h mut dyn FnMut(&str, &mut V);

type PacketIds = (Vec<String>, HashMap<String, i32>);

pub struct Schema {
    root: J,
    ids: HashMap<(String, String), PacketIds>,
}

const MAX_ITEMS: usize = 1 << 20;
const DEPTH: usize = 64;

fn mapping_key(k: &str) -> Option<i64> {
    match k.strip_prefix("0x") {
        Some(h) => i64::from_str_radix(h, 16).ok(),
        None => k.parse().ok(),
    }
}

impl Schema {
    pub fn load(text: &str) -> Result<Self> {
        let root: J = serde_json::from_str(text)?;
        let mut ids = HashMap::new();
        for state in ["configuration", "play"] {
            for dir in ["toClient", "toServer"] {
                let m = &root[state][dir]["types"]["packet"][1][0]["type"][1]["mappings"];
                let Some(m) = m.as_object() else { continue };
                let mut names = Vec::new();
                let mut by_name = HashMap::new();
                for (k, v) in m {
                    let id = mapping_key(k).ok_or_else(|| anyhow!("Bad packet id {k}"))? as usize;
                    let name = v.as_str().unwrap_or_default().to_owned();
                    if names.len() <= id {
                        names.resize(id + 1, String::new());
                    }
                    names[id] = name.clone();
                    by_name.insert(name, id as i32);
                }
                ids.insert((state.into(), dir.into()), (names, by_name));
            }
        }
        Ok(Self { root, ids })
    }

    pub fn name(&self, state: &str, dir: &str, id: i32) -> Option<&str> {
        let (names, _) = self.ids.get(&(state.into(), dir.into()))?;
        names.get(usize::try_from(id).ok()?).map(String::as_str).filter(|n| !n.is_empty())
    }

    pub fn id(&self, state: &str, dir: &str, name: &str) -> Option<i32> {
        self.ids.get(&(state.into(), dir.into()))?.1.get(name).copied()
    }

    pub fn reader<'s>(&'s self, state: &str, dir: &str) -> Ctx<'s> {
        Ctx {
            s: self,
            local: &self.root[state][dir]["types"],
            fallback: &self.root["play"][dir]["types"],
        }
    }
}

pub struct Ctx<'s> {
    s: &'s Schema,
    local: &'s J,
    fallback: &'s J,
}

fn resolve<'a>(stack: &'a [V], path: &str) -> Option<&'a V> {
    let mut level = stack.len().checked_sub(1)?;
    let mut parts = path.split('/').peekable();
    while parts.peek() == Some(&"..") {
        parts.next();
        level = level.checked_sub(1)?;
    }
    let mut v = &stack[level];
    for p in parts {
        v = v.get(p)?;
    }
    Some(v)
}

impl<'s> Ctx<'s> {
    fn named(&self, name: &str) -> Option<&'s J> {
        self.local
            .get(name)
            .or_else(|| self.s.root["types"].get(name))
            .or_else(|| self.fallback.get(name))
    }

    pub fn has(&self, name: &str) -> bool {
        self.named(name).is_some()
    }

    fn packet_type(&self, name: &str) -> Option<&'s J> {
        let fields = &self.local["packet"][1][1]["type"][1]["fields"];
        match fields.get(name) {
            Some(J::String(t)) => self.named(t),
            Some(t) => Some(t),
            None => self.named(&format!("packet_{name}")),
        }
    }

    pub fn read_packet(&self, name: &str, b: &[u8], hook: Hook) -> Result<V> {
        let t = self
            .packet_type(name)
            .ok_or_else(|| anyhow!("No schema for {name}"))?;
        let mut r = R::new(b);
        let mut stack = Vec::new();
        let v = self.read(t, &mut r, &mut stack, hook, 0)?;
        Ok(v)
    }

    pub fn write_packet(&self, name: &str, id: i32, v: &V) -> Result<BytesMut> {
        let t = self
            .packet_type(name)
            .ok_or_else(|| anyhow!("No schema for {name}"))?;
        let mut out = crate::protocol::packet(id);
        let mut stack = Vec::new();
        self.write(t, v, &mut out, &mut stack, 0)
            .with_context(|| format!("writing {name}"))?;
        Ok(out)
    }

    pub fn read_type(&self, name: &str, b: &[u8], hook: Hook) -> Result<(V, usize)> {
        let t = self.named(name).ok_or_else(|| anyhow!("No type {name}"))?;
        let mut r = R::new(b);
        let v = self.read(t, &mut r, &mut Vec::new(), hook, 0)?;
        Ok((v, b.len() - r.remaining()))
    }

    pub fn write_type(&self, name: &str, v: &V, out: &mut BytesMut) -> Result<()> {
        let t = self.named(name).ok_or_else(|| anyhow!("No type {name}"))?;
        self.write(t, v, out, &mut Vec::new(), 0)
    }

    fn count(&self, opts: &J, r: &mut R, stack: &[V], hook: Hook, depth: usize) -> Result<usize> {
        let n = if let Some(t) = opts.get("countType") {
            self.read(t, r, &mut stack.to_vec(), hook, depth + 1)?
                .int()
                .ok_or_else(|| anyhow!("Bad count"))?
        } else {
            match &opts["count"] {
                J::Number(n) => n.as_i64().unwrap_or(0),
                J::String(path) => resolve(stack, path)
                    .and_then(V::int)
                    .ok_or_else(|| anyhow!("Missing count {path}"))?,
                _ => bail!("Array without count"),
            }
        };
        ensure!((0..MAX_ITEMS as i64).contains(&n), "Invalid count {n}");
        Ok(n as usize)
    }

    fn read(&self, t: &J, r: &mut R, stack: &mut Vec<V>, hook: Hook, depth: usize) -> Result<V> {
        ensure!(depth < DEPTH, "Schema nesting limit");
        let (kind, opts) = match t {
            J::String(s) => (s.as_str(), &J::Null),
            J::Array(a) if !a.is_empty() => (a[0].as_str().unwrap_or(""), a.get(1).unwrap_or(&J::Null)),
            _ => bail!("Bad type {t}"),
        };
        Ok(match kind {
            "void" => V::Void,
            "bool" => V::Bool(r.bool()?),
            "u8" => V::Int(r.u8()?.into()),
            "i8" => V::Int(r.i8()?.into()),
            "u16" => V::Int(u16::from_be_bytes(r.take(2)?.try_into()?).into()),
            "i16" => V::Int(r.i16()?.into()),
            "u32" => V::Int(u32::from_be_bytes(r.take(4)?.try_into()?).into()),
            "i32" => V::Int(r.i32()?.into()),
            "u64" | "i64" => V::Int(r.i64()?),
            "f32" => V::F32(r.f32()?),
            "f64" => V::F64(r.f64()?),
            "varint" => V::Int(r.varint()?.into()),
            "varlong" => V::Int(r.varlong()?),
            "UUID" => V::Uuid(r.uuid()?),
            "restBuffer" => V::Bytes(r.rest().to_vec()),
            "anonymousNbt" | "anonOptionalNbt" => {
                let rest = r.rest_preview();
                let mut c = std::io::Cursor::new(rest);
                let tag = nbt::read(&mut c)?;
                r.take(c.position() as usize)?;
                V::Nbt(tag)
            }
            "nbt" | "optionalNbt" => V::Nbt(r.legacy_nbt()?),
            "compressedNbt" => {
                let n = r.i16()?;
                if n < 0 {
                    V::Nbt(None)
                } else {
                    let raw = r.take(n as usize)?;
                    let mut plain = Vec::new();
                    use std::io::Read;
                    flate2::read::GzDecoder::new(raw).take(1 << 21).read_to_end(&mut plain)?;
                    V::Nbt(R::new(&plain).legacy_nbt()?)
                }
            }
            "count" => self.read(&opts["type"], r, stack, hook, depth + 1)?,
            "lpVec3" => {
                let b0 = r.u8()?;
                if b0 == 0 {
                    V::Obj(vec![("x".into(), V::F64(0.0)), ("y".into(), V::F64(0.0)), ("z".into(), V::F64(0.0))])
                } else {
                    let b1 = r.u8()?;
                    let rest = u64::from(u32::from_be_bytes(r.take(4)?.try_into()?));
                    let packed = rest << 16 | u64::from(b1) << 8 | u64::from(b0);
                    let mut scale = u64::from(b0 & 3);
                    if b0 & 4 != 0 {
                        scale |= (r.varint()? as u32 as u64) << 2;
                    }
                    let un = |v: u64| ((v & 0x7fff) as f64).min(32766.0) * 2.0 / 32766.0 - 1.0;
                    let s = scale as f64;
                    V::Obj(vec![
                        ("x".into(), V::F64(un(packed >> 3) * s)),
                        ("y".into(), V::F64(un(packed >> 18) * s)),
                        ("z".into(), V::F64(un(packed >> 33) * s)),
                    ])
                }
            }
            "pstring" => {
                let n = self.count(opts, r, stack, hook, depth)?;
                V::Str(String::from_utf8(r.take(n)?.to_vec())?)
            }
            "buffer" => {
                let n = self.count(opts, r, stack, hook, depth)?;
                V::Bytes(r.take(n)?.to_vec())
            }
            "option" => {
                if r.bool()? {
                    V::Opt(Some(Box::new(self.read(opts, r, stack, hook, depth + 1)?)))
                } else {
                    V::Opt(None)
                }
            }
            "array" => {
                let n = self.count(opts, r, stack, hook, depth)?;
                let mut out = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    out.push(self.read(&opts["type"], r, stack, hook, depth + 1)?);
                }
                V::Arr(out)
            }
            "container" => {
                stack.push(V::Obj(Vec::new()));
                let fields = opts.as_array().ok_or_else(|| anyhow!("Bad container"))?;
                let res = self.read_fields(fields, r, stack, hook, depth);
                let obj = stack.pop().unwrap_or(V::Void);
                res?;
                obj
            }
            "switch" => {
                let case = self.case(opts, stack)?;
                self.read(case, r, stack, hook, depth + 1)?
            }
            "mapper" => {
                let raw = self.read(&opts["type"], r, stack, hook, depth + 1)?;
                let n = raw.int().ok_or_else(|| anyhow!("Bad mapper value"))?;
                let name = opts["mappings"]
                    .as_object()
                    .and_then(|m| m.iter().find(|(k, _)| mapping_key(k) == Some(n)))
                    .and_then(|(_, v)| v.as_str());
                match name {
                    Some(s) => V::Str(s.to_owned()),
                    None => V::Int(n),
                }
            }
            "bitfield" => {
                let fields = opts.as_array().ok_or_else(|| anyhow!("Bad bitfield"))?;
                let bits: u32 = fields.iter().map(|f| f["size"].as_u64().unwrap_or(0) as u32).sum();
                ensure!(bits.is_multiple_of(8) && bits <= 64, "Bad bitfield size");
                let bytes = r.take(bits as usize / 8)?;
                let mut value = 0u64;
                for b in bytes {
                    value = value << 8 | u64::from(*b);
                }
                let mut shift = bits;
                let mut out = Vec::new();
                for f in fields {
                    let size = f["size"].as_u64().unwrap_or(0) as u32;
                    shift -= size;
                    let mask = if size == 64 { u64::MAX } else { (1u64 << size) - 1 };
                    let mut v = ((value >> shift) & mask) as i64;
                    if f["signed"].as_bool() == Some(true) && size < 64 && v >= 1 << (size - 1) {
                        v -= 1 << size;
                    }
                    out.push((f["name"].as_str().unwrap_or_default().to_owned(), V::Int(v)));
                }
                V::Obj(out)
            }
            "bitflags" => {
                let raw = self.read(&opts["type"], r, stack, hook, depth + 1)?;
                let n = raw.int().unwrap_or(0);
                let mut out = vec![("_value".to_owned(), V::Int(n))];
                for (name, bit) in flags(opts) {
                    out.push((name, V::Bool(n & bit != 0)));
                }
                V::Obj(out)
            }
            "registryEntryHolder" => {
                let n = r.varint()?;
                if n == 0 {
                    let o = &opts["otherwise"];
                    let v = self.read(&o["type"], r, stack, hook, depth + 1)?;
                    V::Obj(vec![(o["name"].as_str().unwrap_or("data").to_owned(), v)])
                } else {
                    V::Obj(vec![(opts["baseName"].as_str().unwrap_or("id").to_owned(), V::Int(i64::from(n) - 1))])
                }
            }
            "registryEntryHolderSet" => {
                let n = r.varint()?;
                if n == 0 {
                    let b = &opts["base"];
                    let v = self.read(&b["type"], r, stack, hook, depth + 1)?;
                    V::Obj(vec![(b["name"].as_str().unwrap_or("name").to_owned(), v)])
                } else {
                    ensure!(n > 0 && (n as usize) < MAX_ITEMS, "Bad holder set");
                    let o = &opts["otherwise"];
                    let mut items = Vec::new();
                    for _ in 0..n - 1 {
                        items.push(self.read(&o["type"], r, stack, hook, depth + 1)?);
                    }
                    V::Obj(vec![(o["name"].as_str().unwrap_or("ids").to_owned(), V::Arr(items))])
                }
            }
            "topBitSetTerminatedArray" => {
                let mut items = Vec::new();
                loop {
                    let first = *r.rest_preview().first().ok_or_else(|| anyhow!("Truncated array"))?;
                    let mut tmp = r.rest_preview().to_vec();
                    tmp[0] &= 0x7f;
                    let mut sub = R::new(&tmp);
                    items.push(self.read(&opts["type"], &mut sub, stack, hook, depth + 1)?);
                    r.take(tmp.len() - sub.remaining())?;
                    if first & 0x80 == 0 || items.len() > 64 {
                        break;
                    }
                }
                V::Arr(items)
            }
            "entityMetadataLoop" => {
                let end = opts["endVal"].as_u64().unwrap_or(255) as u8;
                let mut items = Vec::new();
                loop {
                    let first = *r.rest_preview().first().ok_or_else(|| anyhow!("Truncated metadata"))?;
                    if first == end {
                        r.u8()?;
                        break;
                    }
                    items.push(self.read(&opts["type"], r, stack, hook, depth + 1)?);
                    ensure!(items.len() < 1024, "Metadata too long");
                }
                V::Arr(items)
            }
            name => {
                let t = self.named(name).ok_or_else(|| anyhow!("Unknown type {name}"))?;
                ensure!(t != "native", "Unsupported native {name}");
                let mut v = match substitute(t, opts) {
                    Some(t) => self.read(&t, r, stack, hook, depth + 1)?,
                    None => self.read(t, r, stack, hook, depth + 1)?,
                };
                hook(name, &mut v);
                v
            }
        })
    }

    fn read_fields(&self, fields: &[J], r: &mut R, stack: &mut Vec<V>, hook: Hook, depth: usize) -> Result<()> {
        for f in fields {
            if f["anon"].as_bool() == Some(true) {
                self.read_anon(&f["type"], r, stack, hook, depth + 1)?;
            } else {
                let v = self.read(&f["type"], r, stack, hook, depth + 1)?;
                let name = f["name"].as_str().unwrap_or_default().to_owned();
                if let Some(V::Obj(top)) = stack.last_mut() {
                    top.push((name, v));
                }
            }
        }
        Ok(())
    }

    fn read_anon(&self, t: &J, r: &mut R, stack: &mut Vec<V>, hook: Hook, depth: usize) -> Result<()> {
        ensure!(depth < DEPTH, "Schema nesting limit");
        let t = match t {
            J::String(s) if self.named(s).is_some_and(|n| n != "native") => self.named(s).unwrap_or(t),
            _ => t,
        };
        match t {
            J::Array(a) if a.first().and_then(J::as_str) == Some("container") => {
                let fields = a.get(1).and_then(J::as_array).ok_or_else(|| anyhow!("Bad container"))?;
                self.read_fields(fields, r, stack, hook, depth)
            }
            J::Array(a) if a.first().and_then(J::as_str) == Some("switch") => {
                let case = self.case(&a[1], stack)?;
                self.read_anon(case, r, stack, hook, depth + 1)
            }
            _ => {
                let v = self.read(t, r, stack, hook, depth + 1)?;
                if let (V::Obj(fields), Some(V::Obj(top))) = (v, stack.last_mut()) {
                    top.extend(fields);
                }
                Ok(())
            }
        }
    }

    fn case<'a>(&self, opts: &'a J, stack: &[V]) -> Result<&'a J> {
        let path = opts["compareTo"].as_str().unwrap_or_default();
        let key = resolve(stack, path).map(V::key).unwrap_or_default();
        Ok(opts["fields"]
            .get(&key)
            .or_else(|| opts.get("default"))
            .unwrap_or(&VOID))
    }

    fn write(&self, t: &J, v: &V, out: &mut BytesMut, stack: &mut Vec<V>, depth: usize) -> Result<()> {
        ensure!(depth < DEPTH, "Schema nesting limit");
        let (kind, opts) = match t {
            J::String(s) => (s.as_str(), &J::Null),
            J::Array(a) if !a.is_empty() => (a[0].as_str().unwrap_or(""), a.get(1).unwrap_or(&J::Null)),
            _ => bail!("Bad type {t}"),
        };
        let zero = V::Int(0);
        let v = match (v, kind) {
            (V::Void, "bool" | "u8" | "i8" | "u16" | "i16" | "u32" | "i32" | "u64" | "i64" | "f32" | "f64" | "varint" | "varlong") => &zero,
            _ => v,
        };
        let empty_str = V::Str(String::new());
        let empty_arr = V::Arr(Vec::new());
        let empty_obj = V::Obj(Vec::new());
        let v = match (v, kind) {
            (V::Opt(Some(x)), k) if k != "option" => x.as_ref(),
            (V::Opt(None), k) if k != "option" => &V::Void,
            _ => v,
        };
        let v = match (v, kind) {
            (V::Void, "pstring") => &empty_str,
            (V::Void, "array") => &empty_arr,
            (V::Void, "container" | "bitfield" | "bitflags") => &empty_obj,
            (V::Void, "buffer") => {
                let n = opts["count"].as_u64().unwrap_or(0) as usize;
                if opts.get("countType").is_some() {
                    self.write_count(opts, 0, out, stack, depth)?;
                } else {
                    out.extend_from_slice(&vec![0; n.min(1 << 16)]);
                }
                return Ok(());
            }
            (V::Void, "anonymousNbt") => {
                out.extend_from_slice(&[8, 0, 0]);
                return Ok(());
            }
            (V::Void, "UUID") => {
                out.extend_from_slice(&[0; 16]);
                return Ok(());
            }
            _ => v,
        };
        let int = |v: &V| v.int().ok_or_else(|| anyhow!("Expected integer for {kind}, got {v:?}"));
        match kind {
            "void" => {}
            "bool" => out.put_u8(u8::from(int(v)? != 0)),
            "u8" | "i8" => out.put_u8(int(v)? as u8),
            "u16" | "i16" => out.put_u16(int(v)? as u16),
            "u32" | "i32" => out.put_u32(int(v)? as u32),
            "u64" | "i64" => out.put_i64(int(v)?),
            "f32" => out.put_f32(match v {
                V::F32(f) => *f,
                V::F64(f) => *f as f32,
                _ => int(v)? as f32,
            }),
            "f64" => out.put_f64(match v {
                V::F64(f) => *f,
                V::F32(f) => f64::from(*f),
                _ => int(v)? as f64,
            }),
            "varint" => write_varint(out, int(v)? as i32),
            "varlong" => wire::varlong(out, int(v)?),
            "UUID" => match v {
                V::Uuid(u) => out.extend_from_slice(u),
                _ => bail!("Expected UUID"),
            },
            "restBuffer" => match v {
                V::Bytes(b) => out.extend_from_slice(b),
                _ => bail!("Expected bytes"),
            },
            "compressedNbt" => match v {
                V::Nbt(Some(t)) => {
                    let mut plain = BytesMut::new();
                    wire::legacy_nbt(&mut plain, Some(t));
                    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                    std::io::Write::write_all(&mut z, &plain)?;
                    let gz = z.finish()?;
                    out.put_i16(gz.len() as i16);
                    out.extend_from_slice(&gz);
                }
                _ => out.put_i16(-1),
            },
            "count" => {
                let target = opts["countFor"].as_str().unwrap_or_default();
                let n = match stack.last().and_then(|p| p.get(target)) {
                    Some(V::Arr(a)) => a.len(),
                    Some(V::Bytes(b)) => b.len(),
                    _ => 0,
                };
                self.write(&opts["type"], &V::Int(n as i64), out, stack, depth + 1)?;
            }
            "nbt" | "optionalNbt" => match v {
                V::Nbt(t) => wire::legacy_nbt(out, t.as_ref()),
                V::Void => out.put_u8(0),
                _ => bail!("Expected NBT"),
            },
            "anonymousNbt" | "anonOptionalNbt" => match v {
                V::Nbt(Some(t)) => nbt::write(out, t),
                V::Str(json) => nbt::write(out, &super::v1_16_5::text::json(json)),
                V::Nbt(None) | V::Void => out.put_u8(0),
                _ => bail!("Expected NBT"),
            },
            "lpVec3" => {
                let f = |k: &str| match v.get(k) {
                    Some(V::F64(x)) => *x,
                    Some(V::F32(x)) => f64::from(*x),
                    Some(V::Int(x)) => *x as f64,
                    _ => 0.0,
                };
                wire::lp_vec3(out, [f("x"), f("y"), f("z")]);
            }
            "pstring" => {
                let s = v.str().ok_or_else(|| anyhow!("Expected string"))?;
                self.write_count(opts, s.len(), out, stack, depth)?;
                out.extend_from_slice(s.as_bytes());
            }
            "buffer" => {
                let b = match v {
                    V::Bytes(b) => b,
                    _ => bail!("Expected buffer"),
                };
                self.write_count(opts, b.len(), out, stack, depth)?;
                out.extend_from_slice(b);
            }
            "option" => match v {
                V::Opt(Some(x)) => {
                    out.put_u8(1);
                    self.write(opts, x, out, stack, depth + 1)?;
                }
                V::Opt(None) | V::Void => out.put_u8(0),
                other => {
                    out.put_u8(1);
                    self.write(opts, other, out, stack, depth + 1)?;
                }
            },
            "array" => {
                let items = match v {
                    V::Arr(a) => a,
                    _ => bail!("Expected array"),
                };
                self.write_count(opts, items.len(), out, stack, depth)?;
                for x in items {
                    self.write(&opts["type"], x, out, stack, depth + 1)?;
                }
            }
            "container" => {
                let fields = opts.as_array().ok_or_else(|| anyhow!("Bad container"))?;
                stack.push(v.clone());
                let res = self.write_fields(fields, v, out, stack, depth);
                stack.pop();
                res?;
            }
            "switch" => {
                let case = self.case(opts, stack)?;
                self.write(case, v, out, stack, depth + 1)?;
            }
            "mapper" => {
                let n = match v {
                    V::Str(s) => opts["mappings"]
                        .as_object()
                        .and_then(|m| m.iter().find(|(_, name)| name.as_str() == Some(s)))
                        .and_then(|(k, _)| mapping_key(k))
                        .ok_or_else(|| anyhow!("No mapping for {s}"))?,
                    other => int(other)?,
                };
                self.write(&opts["type"], &V::Int(n), out, stack, depth + 1)?;
            }
            "bitfield" => {
                let fields = opts.as_array().ok_or_else(|| anyhow!("Bad bitfield"))?;
                let bits: u32 = fields.iter().map(|f| f["size"].as_u64().unwrap_or(0) as u32).sum();
                let mut value = 0u64;
                for f in fields {
                    let size = f["size"].as_u64().unwrap_or(0) as u32;
                    let mask = if size == 64 { u64::MAX } else { (1u64 << size) - 1 };
                    let x = v.get(f["name"].as_str().unwrap_or_default()).and_then(V::int).unwrap_or(0);
                    value = value << size | (x as u64 & mask);
                }
                for i in (0..bits / 8).rev() {
                    out.put_u8((value >> (i * 8)) as u8);
                }
            }
            "bitflags" => {
                let mut n = v.get("_value").and_then(V::int).unwrap_or(0);
                for (name, bit) in flags(opts) {
                    match v.get(&name) {
                        Some(V::Bool(true)) => n |= bit,
                        Some(V::Bool(false)) => n &= !bit,
                        _ => {}
                    }
                }
                self.write(&opts["type"], &V::Int(n), out, stack, depth + 1)?;
            }
            "registryEntryHolder" => {
                let base = opts["baseName"].as_str().unwrap_or("id");
                if let Some(id) = v.get(base).and_then(V::int) {
                    write_varint(out, id as i32 + 1);
                } else {
                    let o = &opts["otherwise"];
                    let inner = v
                        .get(o["name"].as_str().unwrap_or("data"))
                        .ok_or_else(|| anyhow!("Empty holder"))?;
                    write_varint(out, 0);
                    self.write(&o["type"], inner, out, stack, depth + 1)?;
                }
            }
            "registryEntryHolderSet" => {
                let b = &opts["base"];
                let o = &opts["otherwise"];
                if let Some(x) = v.get(b["name"].as_str().unwrap_or("name")) {
                    write_varint(out, 0);
                    self.write(&b["type"], x, out, stack, depth + 1)?;
                } else {
                    let items = match v.get(o["name"].as_str().unwrap_or("ids")) {
                        Some(V::Arr(a)) => a,
                        _ => bail!("Bad holder set"),
                    };
                    write_varint(out, items.len() as i32 + 1);
                    for x in items {
                        self.write(&o["type"], x, out, stack, depth + 1)?;
                    }
                }
            }
            "topBitSetTerminatedArray" => {
                let items = match v {
                    V::Arr(a) => a,
                    _ => bail!("Expected array"),
                };
                ensure!(!items.is_empty(), "Empty terminated array");
                for (i, x) in items.iter().enumerate() {
                    let start = out.len();
                    self.write(&opts["type"], x, out, stack, depth + 1)?;
                    if i + 1 < items.len() {
                        out[start] |= 0x80;
                    }
                }
            }
            "entityMetadataLoop" => {
                let items = match v {
                    V::Arr(a) => a,
                    _ => bail!("Expected metadata"),
                };
                for x in items {
                    self.write(&opts["type"], x, out, stack, depth + 1)?;
                }
                out.put_u8(opts["endVal"].as_u64().unwrap_or(255) as u8);
            }
            name => {
                let t = self.named(name).ok_or_else(|| anyhow!("Unknown type {name}"))?;
                match substitute(t, opts) {
                    Some(t) => self.write(&t, v, out, stack, depth + 1)?,
                    None => self.write(t, v, out, stack, depth + 1)?,
                }
            }
        }
        Ok(())
    }

    fn write_count(&self, opts: &J, n: usize, out: &mut BytesMut, stack: &mut Vec<V>, depth: usize) -> Result<()> {
        if let Some(t) = opts.get("countType") {
            self.write(t, &V::Int(n as i64), out, stack, depth + 1)?;
        }
        Ok(())
    }

    fn write_fields(&self, fields: &[J], v: &V, out: &mut BytesMut, stack: &mut Vec<V>, depth: usize) -> Result<()> {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for f in fields {
            if let Some(field) = array_count_field(&f["type"]) {
                if let Some(V::Arr(a)) = v.get(f["name"].as_str().unwrap_or_default()) {
                    counts.insert(field, a.len());
                }
            }
        }
        for f in fields {
            if f["anon"].as_bool() == Some(true) {
                self.write_anon(&f["type"], v, out, stack, depth + 1)?;
                continue;
            }
            let name = f["name"].as_str().unwrap_or_default();
            let owned;
            let x = match counts.get(name) {
                Some(n) => {
                    owned = V::Int(*n as i64);
                    &owned
                }
                None => v.get(name).unwrap_or(&V::Void),
            };
            self.write(&f["type"], x, out, stack, depth + 1)
                .with_context(|| format!("field {name}"))?;
        }
        Ok(())
    }

    fn write_anon(&self, t: &J, v: &V, out: &mut BytesMut, stack: &mut Vec<V>, depth: usize) -> Result<()> {
        ensure!(depth < DEPTH, "Schema nesting limit");
        let t = match t {
            J::String(s) if self.named(s).is_some_and(|n| n != "native") => self.named(s).unwrap_or(t),
            _ => t,
        };
        match t {
            J::Array(a) if a.first().and_then(J::as_str) == Some("container") => {
                let fields = a.get(1).and_then(J::as_array).ok_or_else(|| anyhow!("Bad container"))?;
                self.write_fields(fields, v, out, stack, depth)
            }
            J::Array(a) if a.first().and_then(J::as_str) == Some("switch") => {
                let case = self.case(&a[1], stack)?;
                self.write_anon(case, v, out, stack, depth + 1)
            }
            _ => self.write(t, v, out, stack, depth + 1),
        }
    }
}

fn substitute(t: &J, args: &J) -> Option<J> {
    let args = args.as_object().filter(|a| !a.is_empty())?;
    fn walk(t: &J, args: &serde_json::Map<String, J>) -> J {
        match t {
            J::String(s) => match s.strip_prefix('$').and_then(|k| args.get(k)) {
                Some(v) => v.clone(),
                None => t.clone(),
            },
            J::Array(a) => J::Array(a.iter().map(|x| walk(x, args)).collect()),
            J::Object(o) => J::Object(o.iter().map(|(k, x)| (k.clone(), walk(x, args))).collect()),
            other => other.clone(),
        }
    }
    Some(walk(t, args))
}

static VOID: std::sync::LazyLock<J> = std::sync::LazyLock::new(|| J::String("void".into()));

fn flags(opts: &J) -> Vec<(String, i64)> {
    match &opts["flags"] {
        J::Array(a) => a
            .iter()
            .enumerate()
            .filter_map(|(i, n)| n.as_str().map(|s| (s.to_owned(), 1i64 << i)))
            .collect(),
        J::Object(m) => m
            .iter()
            .filter_map(|(k, v)| v.as_i64().map(|b| (k.clone(), b)))
            .collect(),
        _ => Vec::new(),
    }
}

fn array_count_field(t: &J) -> Option<&str> {
    let a = t.as_array()?;
    if a.first()?.as_str()? != "array" {
        return None;
    }
    let c = a.get(1)?.get("count")?.as_str()?;
    (!c.contains('/')).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_packets() {
        let s = Schema::load(include_str!("../../assets/protocol/1.21.11.json")).unwrap();
        let ctx = s.reader("play", "toClient");
        let mut p = BytesMut::new();
        write_varint(&mut p, 5);
        p.extend_from_slice(&[7; 16]);
        write_varint(&mut p, 3);
        for v in [1.0f64, 2.0, 3.0] {
            p.put_f64(v);
        }
        wire::lp_vec3(&mut p, [0.5, 0.0, -0.25]);
        p.extend_from_slice(&[1, 2, 3]);
        write_varint(&mut p, 9);
        let v = ctx.read_packet("spawn_entity", &p, &mut |_, _| {}).unwrap();
        assert_eq!(v.get("objectData"), Some(&V::Int(9)));
        let out = ctx.write_packet("spawn_entity", 1, &v).unwrap();
        assert_eq!(&out[1..], &p[..]);
    }
    #[test]
    fn reads_1_21_4_slot() {
        let s = Schema::load(include_str!("../../assets/protocol/1.21.4.json")).unwrap();
        let ctx = s.reader("play", "toClient");
        let mut p = BytesMut::new();
        write_varint(&mut p, 0);
        write_varint(&mut p, 1);
        p.put_i16(36);
        write_varint(&mut p, 2);
        write_varint(&mut p, 5);
        write_varint(&mut p, 1);
        write_varint(&mut p, 0);
        write_varint(&mut p, 5);
        crate::protocol::text(&mut p, "Hi");
        let mut seen = Vec::new();
        let v = ctx
            .read_packet("set_slot", &p, &mut |n, _| seen.push(n.to_owned()))
            .unwrap();
        assert!(seen.iter().any(|n| n == "Slot"));
        let out = ctx.write_packet("set_slot", 0x14, &v).unwrap();
        assert_eq!(&out[1..], &p[..]);
    }
}
