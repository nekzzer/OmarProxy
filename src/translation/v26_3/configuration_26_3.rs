use crate::{
    registries_26_3::{self, Registry},
    registry_map::RegistryMap,
    registry_tags::Tags,
};
use anyhow::{ensure, Result};
use bytes::BytesMut;
use std::collections::HashMap;
pub struct Configuration {
    registries: HashMap<String, Registry>,
    tags: Option<Tags>,
    bytes: usize,
}
pub struct Prepared {
    pub packets: Vec<BytesMut>,
    pub maps: HashMap<String, RegistryMap>,
}
impl Default for Configuration {
    fn default() -> Self {
        Self::new()
    }
}
impl Configuration {
    pub fn new() -> Self {
        Self {
            registries: HashMap::new(),
            tags: None,
            bytes: 0,
        }
    }
    pub fn registry(&mut self, packet: &[u8]) -> Result<()> {
        ensure!(
            self.bytes + packet.len() <= 16 * 1024 * 1024,
            "Configuration budget exceeded"
        );
        let r = Registry::decode(packet)?;
        ensure!(
            !self.registries.contains_key(&r.name),
            "Duplicate registry data"
        );
        ensure!(
            r.entries.iter().all(|e| e.value.is_some()),
            "Request explicit registry values: known packs must not be accepted across versions"
        );
        self.bytes += packet.len();
        self.registries.insert(r.name.clone(), r);
        Ok(())
    }
    pub fn tags(&mut self, packet: &[u8]) -> Result<()> {
        ensure!(self.tags.is_none(), "Duplicate initial tags");
        ensure!(
            self.bytes + packet.len() <= 16 * 1024 * 1024,
            "Configuration budget exceeded"
        );
        let tags = Tags::decode(packet)?;
        self.bytes += packet.len();
        self.tags = Some(tags);
        Ok(())
    }

    pub fn finish(self, mut maps: HashMap<String, RegistryMap>) -> Result<Prepared> {
        let templates = registries_26_3::client_registries()?;
        ensure!(
            self.registries.len() == templates.len(),
            "Registry set differs; new/missing registries require explicit handling"
        );
        let mut packets = Vec::new();
        for template in templates {
            let source = self
                .registries
                .get(&template.name)
                .ok_or_else(|| anyhow::anyhow!("Missing registry {}", template.name))?;
            ensure!(
                !maps.contains_key(&template.name),
                "Static map conflicts with dynamic registry"
            );
            let (target, mapping) = if template.name == "minecraft:dimension_type" {
                registries_26_3::dimensions(source)?
            } else if template.name == "minecraft:worldgen/biome" {
                let biomes = crate::biomes_26_3::translate(source)?;
                if !biomes.downgraded.is_empty() {
                    tracing::debug!(
                        count = biomes.downgraded.len(),
                        "Biome presentation downgraded to 774 templates"
                    );
                }
                (biomes.registry, biomes.mapping)
            } else {
                let source_keys = source
                    .entries
                    .iter()
                    .map(|e| e.key.clone())
                    .collect::<Vec<_>>();
                let target_keys = template
                    .entries
                    .iter()
                    .map(|e| e.key.clone())
                    .collect::<Vec<_>>();
                let mapping = RegistryMap::build(&source_keys, &target_keys)?;
                ensure!(
                    source.entries.len() == template.entries.len(),
                    "Registry membership changed: {}",
                    source.name
                );
                for e in &source.entries {
                    let target = template
                        .entries
                        .iter()
                        .find(|t| t.key == e.key)
                        .ok_or_else(|| anyhow::anyhow!("Unsupported entry {}", e.key))?;
                    ensure!(
                        e.value == target.value,
                        "Registry value needs schema conversion: {} / {}",
                        source.name,
                        e.key
                    );
                }
                (template, mapping)
            };
            maps.insert(target.name.clone(), mapping);
            packets.push(target.encode());
        }
        let tags = self
            .tags
            .ok_or_else(|| anyhow::anyhow!("Missing tags before finish configuration"))?;
        packets.push(tags.translate(&maps)?.encode());
        packets.push(crate::protocol::packet(3));
        Ok(Prepared { packets, maps })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_registry() {
        let r = registries_26_3::client_registries()
            .unwrap()
            .remove(0)
            .encode();
        let mut c = Configuration::new();
        c.registry(&r).unwrap();
        assert!(c.registry(&r).is_err());
    }
    #[test]
    fn missing_registry_blocks_finish() {
        assert!(Configuration::new().finish(HashMap::new()).is_err());
    }
    #[test]
    fn atomic_prepare() {
        let mut c = Configuration::new();
        for r in registries_26_3::client_registries().unwrap() {
            c.registry(&r.encode()).unwrap();
        }
        c.tags(&[13, 0]).unwrap();
        let prepared = c.finish(HashMap::new()).unwrap();
        assert_eq!(prepared.packets.len(), 25);
        assert_eq!(prepared.maps.len(), 23);
        assert_eq!(&prepared.packets[24][..], &[3]);
    }
}
