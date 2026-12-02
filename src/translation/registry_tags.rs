use crate::{protocol::*, registry_map::RegistryMap};
use anyhow::{ensure, Result};
use bytes::{Buf, BytesMut};
use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
};
#[derive(Debug, Clone, PartialEq)]
pub struct TagGroup {
    pub registry: String,
    pub tags: Vec<(String, Vec<i32>)>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Tags(pub Vec<TagGroup>);
fn count(c: &mut Cursor<&[u8]>, max: usize) -> Result<usize> {
    let n = read_varint(c)?;
    ensure!(n >= 0 && n as usize <= max, "Invalid tag count");
    Ok(n as usize)
}
impl Tags {
    pub fn decode(input: &[u8]) -> Result<Self> {
        let mut c = Cursor::new(input);
        ensure!(read_varint(&mut c)? == 0x0d, "Expected configuration tags");
        let groups = count(&mut c, 1024)?;
        let mut out = Vec::new();
        let mut registries = HashSet::new();
        let mut budget = 1_000_000usize;
        for _ in 0..groups {
            let registry = read_string(&mut c, 32767)?;
            ensure!(
                registries.insert(registry.clone()),
                "Duplicate tag registry"
            );
            let n = count(&mut c, 65536)?;
            ensure!(n <= budget, "Tag budget exceeded");
            budget -= n;
            let mut tags = Vec::new();
            let mut names = HashSet::new();
            for _ in 0..n {
                let name = read_string(&mut c, 32767)?;
                ensure!(names.insert(name.clone()), "Duplicate tag name");
                let len = count(&mut c, budget)?;
                budget -= len;
                let mut entries = Vec::new();
                for _ in 0..len {
                    let id = read_varint(&mut c)?;
                    ensure!(id >= 0, "Negative tag member");
                    entries.push(id)
                }
                tags.push((name, entries));
            }
            out.push(TagGroup { registry, tags });
        }
        ensure!(!c.has_remaining(), "Trailing tag bytes");
        Ok(Self(out))
    }
    pub fn encode(&self) -> BytesMut {
        let mut out = packet(0x0d);
        write_varint(&mut out, self.0.len() as i32);
        for group in &self.0 {
            write_string(&mut out, &group.registry);
            write_varint(&mut out, group.tags.len() as i32);
            for (name, entries) in &group.tags {
                write_string(&mut out, name);
                write_varint(&mut out, entries.len() as i32);
                for id in entries {
                    write_varint(&mut out, *id)
                }
            }
        }
        out
    }

    pub fn translate(&self, maps: &HashMap<String, RegistryMap>) -> Result<Self> {
        let mut groups = Vec::new();
        for group in &self.0 {
            let map = maps
                .get(&group.registry)
                .ok_or_else(|| anyhow::anyhow!("Missing tag registry map {}", group.registry))?;
            let mut tags = Vec::new();
            for (name, entries) in &group.tags {
                let (mapped, lost) = map.tag_to_client(entries)?;
                ensure!(
                    lost == 0,
                    "Unsupported members in {} / {}",
                    group.registry,
                    name
                );
                tags.push((name.clone(), mapped));
            }
            groups.push(TagGroup {
                registry: group.registry.clone(),
                tags,
            });
        }
        Ok(Self(groups))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_roundtrip() {
        let input = include_bytes!("../../assets/tags-1.21.11.bin");
        let tags = Tags::decode(input).unwrap();
        assert_eq!(tags.0.len(), 12);
        assert_eq!(&tags.encode()[..], input);
    }
    #[test]
    fn reorder() {
        let tags = Tags(vec![TagGroup {
            registry: "r".into(),
            tags: vec![("t".into(), vec![0, 1])],
        }]);
        let maps = HashMap::from([(
            "r".into(),
            RegistryMap {
                to_client: vec![1, 0],
                to_server: vec![1, 0],
            },
        )]);
        assert_eq!(tags.translate(&maps).unwrap().0[0].tags[0].1, vec![1, 0]);
    }
    #[test]
    fn no_missing_mapping_or_loss() {
        let tags = Tags(vec![TagGroup {
            registry: "r".into(),
            tags: vec![("t".into(), vec![0])],
        }]);
        assert!(tags.translate(&HashMap::new()).is_err());
        assert!(tags
            .translate(&HashMap::from([(
                "r".into(),
                RegistryMap {
                    to_client: vec![-1],
                    to_server: vec![]
                }
            )]))
            .is_err());
    }
    #[test]
    fn every_truncation_rejected() {
        let packet = Tags(vec![TagGroup {
            registry: "r".into(),
            tags: vec![("t".into(), vec![0, 500])],
        }])
        .encode();
        for i in 0..packet.len() {
            assert!(Tags::decode(&packet[..i]).is_err());
        }
    }
}
