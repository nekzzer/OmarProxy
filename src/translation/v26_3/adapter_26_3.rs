use crate::{
    configuration_26_3::{Configuration, Prepared},
    protocol::*,
    registry_map::RegistryMap,
};
use anyhow::{ensure, Result};
use bytes::{Buf, BytesMut};
use std::{collections::HashMap, io::Cursor};
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Configuration,
    AwaitingAcknowledgement,
    Play,
}
pub struct Adapter {
    pub phase: Phase,
    configuration: Configuration,
    maps: HashMap<String, RegistryMap>,
    sections: Option<usize>,
}
impl Default for Adapter {
    fn default() -> Self {
        Self::new()
    }
}
impl Adapter {
    pub fn new() -> Self {
        Self {
            phase: Phase::Configuration,
            configuration: Configuration::new(),
            maps: HashMap::new(),
            sections: None,
        }
    }

    pub fn static_map(&mut self, name: String, map: RegistryMap) -> Result<()> {
        ensure!(
            self.phase == Phase::Configuration,
            "Cannot replace maps during play"
        );
        ensure!(!self.maps.contains_key(&name), "Duplicate static map");
        self.maps.insert(name, map);
        Ok(())
    }
    pub fn clientbound(&mut self, input: &[u8]) -> Result<Vec<BytesMut>> {
        let pid = id(input)?;
        match self.phase {
            Phase::Configuration => match pid {
                7 => {
                    self.configuration.registry(input)?;
                    Ok(vec![])
                }
                13 => {
                    self.configuration.tags(input)?;
                    Ok(vec![])
                }
                3 => {
                    ensure!(input.len() == 1, "Invalid finish configuration");

                    let configuration = std::mem::take(&mut self.configuration);
                    let Prepared { packets, maps } =
                        configuration.finish(std::mem::take(&mut self.maps))?;
                    self.maps = maps;
                    self.phase = Phase::AwaitingAcknowledgement;
                    Ok(packets)
                }
                4 => {
                    ensure!(input.len() == 9, "Invalid configuration keepalive");
                    Ok(vec![BytesMut::from(input)])
                }
                _ => anyhow::bail!("Unsupported 777 configuration packet {pid:#x}"),
            },
            Phase::AwaitingAcknowledgement => {
                anyhow::bail!("Server sent play before client configuration acknowledgement")
            }
            Phase::Play => {
                let result = match pid {
                    0x32 => {
                        let dimensions = &self
                            .maps
                            .get("minecraft:dimension_type")
                            .ok_or_else(|| anyhow::anyhow!("Missing dimensions"))?
                            .to_client;
                        let output = crate::login_26_3::translate(input, dimensions)?;
                        self.sections = Some(section_count_from_login(&output)?);
                        output
                    }
                    0x2e => crate::chunk_26_3::translate(
                        input,
                        self.sections
                            .ok_or_else(|| anyhow::anyhow!("Chunk before login"))?,
                        &crate::static_26_3::mappings().blocks.to_client,
                        &self
                            .maps
                            .get("minecraft:worldgen/biome")
                            .ok_or_else(|| anyhow::anyhow!("Missing biomes"))?
                            .to_client,
                    )?,
                    0x01 => crate::entities_26_3::spawn(input)?,
                    0x7c | 0x7d | 0x20 => crate::ui_26_3::translate(input)?,
                    0x49 => crate::movement_26_3::teleport(input)?,
                    0x2d => crate::translate_26_3::keepalive(
                        input,
                        crate::translate_26_3::Direction::ToClient,
                    )?,
                    _ => anyhow::bail!("Unsupported 777 play packet {pid:#x}"),
                };
                Ok(vec![result])
            }
        }
    }
    pub fn serverbound(&mut self, input: &[u8]) -> Result<BytesMut> {
        let pid = id(input)?;
        match self.phase {
            Phase::AwaitingAcknowledgement => {
                ensure!(
                    pid == 3 && input.len() == 1,
                    "Expected finish acknowledgement"
                );
                self.phase = Phase::Play;
                Ok(BytesMut::from(input))
            }
            Phase::Play => match pid {
                0 | 0x1d..=0x20 => crate::movement_26_3::serverbound(input),
                0x1b => crate::translate_26_3::keepalive(
                    input,
                    crate::translate_26_3::Direction::ToServer,
                ),
                _ => anyhow::bail!("Unsupported 774 play packet {pid:#x}"),
            },
            Phase::Configuration => {
                ensure!(
                    pid == 4 && input.len() == 9,
                    "Unsupported client configuration packet {pid:#x}"
                );
                Ok(BytesMut::from(input))
            }
        }
    }
}
fn section_count_from_login(input: &[u8]) -> Result<usize> {
    let mut c = Cursor::new(input);
    read_varint(&mut c)?;
    ensure!(c.remaining() >= 5, "Truncated login");
    c.advance(5);
    let count = read_varint(&mut c)?;
    ensure!((0..=1024).contains(&count), "Invalid worlds");
    for _ in 0..count {
        read_string(&mut c, 32767)?;
    }
    for _ in 0..3 {
        read_varint(&mut c)?;
    }
    ensure!(c.remaining() >= 3, "Truncated flags");
    c.advance(3);
    let dimension = read_varint(&mut c)?;
    let registry = crate::registries_26_3::client_registries()?
        .into_iter()
        .find(|r| r.name == "minecraft:dimension_type")
        .unwrap();
    ensure!(dimension >= 0, "Negative dimension");
    let entry = registry
        .entries
        .get(dimension as usize)
        .ok_or_else(|| anyhow::anyhow!("Unknown dimension"))?;
    let Some(crate::nbt::Tag::Compound(fields)) = &entry.value else {
        anyhow::bail!("Invalid dimension template")
    };
    let Some((_, crate::nbt::Tag::Int(height))) = fields.iter().find(|(k, _)| k == b"height")
    else {
        anyhow::bail!("Missing dimension height")
    };
    ensure!(
        *height > 0 && *height <= 1024 && height % 16 == 0,
        "Invalid dimension height"
    );
    Ok(*height as usize / 16)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buffered_configuration_and_ack() {
        let mut a = Adapter::new();
        for registry in crate::registries_26_3::client_registries().unwrap() {
            assert!(a.clientbound(&registry.encode()).unwrap().is_empty());
        }
        a.clientbound(&[13, 0]).unwrap();
        let packets = a.clientbound(&[3]).unwrap();
        assert_eq!(packets.len(), 25);
        assert_eq!(a.phase, Phase::AwaitingAcknowledgement);
        assert!(a.clientbound(&[0x32]).is_err());
        a.serverbound(&[3]).unwrap();
        assert_eq!(a.phase, Phase::Play);
        assert!(a.clientbound(&[0x12]).is_err());
    }
    #[test]
    fn chunk_before_login_rejected() {
        let mut a = Adapter::new();
        a.phase = Phase::Play;
        assert!(a.clientbound(&[0x2e]).is_err());
    }
    #[test]
    fn native_login_height() {
        assert_eq!(
            section_count_from_login(&crate::world::login()).unwrap(),
            24
        );
    }
}
