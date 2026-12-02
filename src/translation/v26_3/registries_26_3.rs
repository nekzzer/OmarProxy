use crate::{
    nbt::{self, Tag},
    protocol::*,
    registry_map::RegistryMap,
};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::io::Cursor;
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub value: Option<Tag>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Registry {
    pub name: String,
    pub entries: Vec<Entry>,
}
impl Registry {
    pub fn decode(input: &[u8]) -> Result<Self> {
        let mut c = Cursor::new(input);
        ensure!(read_varint(&mut c)? == 7, "Expected registry data");
        let name = read_string(&mut c, 32767)?;
        let count = read_varint(&mut c)?;
        ensure!((0..=65536).contains(&count), "Invalid registry count");
        let mut entries = Vec::new();
        let mut keys = std::collections::HashSet::new();
        for _ in 0..count {
            let key = read_string(&mut c, 32767)?;
            ensure!(keys.insert(key.clone()), "Duplicate registry key");
            ensure!(c.has_remaining(), "Missing registry presence flag");
            let present = c.get_u8();
            ensure!(present <= 1, "Invalid presence flag");
            let value = if present == 1 {
                Some(nbt::read(&mut c)?.ok_or_else(|| anyhow::anyhow!("Missing registry value"))?)
            } else {
                None
            };
            entries.push(Entry { key, value });
        }
        ensure!(!c.has_remaining(), "Trailing registry bytes");
        Ok(Self { name, entries })
    }
    pub fn encode(&self) -> BytesMut {
        let mut out = packet(7);
        write_string(&mut out, &self.name);
        write_varint(&mut out, self.entries.len() as i32);
        for entry in &self.entries {
            write_string(&mut out, &entry.key);
            out.put_u8(u8::from(entry.value.is_some()));
            if let Some(t) = &entry.value {
                nbt::write(&mut out, t)
            }
        }
        out
    }
}
pub fn client_registries() -> Result<Vec<Registry>> {
    let bytes = &include_bytes!("../../../assets/registries-1.21.11.bin")[..];
    let mut c = Cursor::new(bytes);
    let mut result = Vec::new();
    while c.has_remaining() {
        let len = read_varint(&mut c)?;
        ensure!(
            len > 0 && len as usize <= c.remaining(),
            "Invalid embedded frame"
        );
        let start = c.position() as usize;
        result.push(Registry::decode(&bytes[start..start + len as usize])?);
        c.advance(len as usize);
    }
    Ok(result)
}
fn integer(tag: &Tag, key: &[u8]) -> Result<i32> {
    let Tag::Compound(fields) = tag else {
        anyhow::bail!("Dimension must be compound")
    };
    match fields.iter().find(|(name, _)| name == key).map(|(_, v)| v) {
        Some(Tag::Int(n)) => Ok(*n),
        _ => anyhow::bail!("Missing dimension integer {}", String::from_utf8_lossy(key)),
    }
}

pub fn dimensions(source: &Registry) -> Result<(Registry, RegistryMap)> {
    ensure!(source.name == "minecraft:dimension_type", "Wrong registry");
    let target = client_registries()?
        .into_iter()
        .find(|r| r.name == source.name)
        .ok_or_else(|| anyhow::anyhow!("Missing dimension templates"))?;
    for entry in &source.entries {
        let old = entry.value.as_ref().ok_or_else(|| {
            anyhow::anyhow!("Known-pack omission must be resolved before translation")
        })?;
        let template = target
            .entries
            .iter()
            .find(|e| e.key == entry.key)
            .ok_or_else(|| anyhow::anyhow!("Unsupported custom dimension {}", entry.key))?;
        let new = template.value.as_ref().unwrap();
        for key in [b"min_y".as_slice(), b"height", b"logical_height"] {
            ensure!(
                integer(old, key)? == integer(new, key)?,
                "Dimension geometry differs: {} / {}",
                entry.key,
                String::from_utf8_lossy(key)
            );
        }
    }
    let mapping = RegistryMap::build(
        &source
            .entries
            .iter()
            .map(|e| e.key.clone())
            .collect::<Vec<_>>(),
        &target
            .entries
            .iter()
            .map(|e| e.key.clone())
            .collect::<Vec<_>>(),
    )?;
    Ok((target, mapping))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_registry_roundtrip() {
        let regs = client_registries().unwrap();
        assert_eq!(regs.len(), 23);
        for registry in regs {
            assert_eq!(Registry::decode(&registry.encode()).unwrap(), registry);
        }
    }
    #[test]
    fn dimensions_reordered() {
        let mut source = client_registries()
            .unwrap()
            .into_iter()
            .find(|r| r.name == "minecraft:dimension_type")
            .unwrap();
        source.entries.reverse();
        let (_, map) = dimensions(&source).unwrap();
        assert_eq!(map.to_client, vec![3, 2, 1, 0]);
    }
    #[test]
    fn mismatched_geometry_rejected() {
        let mut r = client_registries()
            .unwrap()
            .into_iter()
            .find(|r| r.name == "minecraft:dimension_type")
            .unwrap();
        if let Some(Tag::Compound(fields)) = &mut r.entries[0].value {
            *fields.iter_mut().find(|(n, _)| n == b"height").unwrap() =
                (b"height".to_vec(), Tag::Int(512));
        }
        assert!(dimensions(&r).is_err());
    }
    #[test]
    fn omitted_data_rejected() {
        let mut r = client_registries()
            .unwrap()
            .into_iter()
            .find(|r| r.name == "minecraft:dimension_type")
            .unwrap();
        r.entries[0].value = None;
        assert!(dimensions(&r).is_err());
    }
    #[test]
    fn truncated_registry_rejected() {
        assert!(Registry::decode(&[7, 0, 1]).is_err());
    }
}
