use crate::protocol::*;
use anyhow::Result;
use bytes::BytesMut;
use pumbo_protocol::{Direction, Phase, ProtocolVersion};
use pumbo_translate_mv as mv;
use std::{
    io::Cursor,
    sync::{Arc, OnceLock},
};

fn version_data(protocol: i32) -> Result<mv::VersionData> {
    let version = ProtocolVersion(protocol);
    let tables = pumbo_data::tables(version)?;
    let short = |s: &str| pumbo_data::short_name(s).to_string();
    let mut packets: [[Vec<String>; 2]; 2] = Default::default();
    for p in &tables.packets {
        let phase = match p.phase {
            Phase::Configuration => 0,
            Phase::Play => 1,
            _ => continue,
        };
        let bound = usize::from(p.direction == Direction::Serverbound);
        let id = usize::try_from(p.id)?;
        if packets[phase][bound].len() <= id {
            packets[phase][bound].resize(id + 1, String::new());
        }
        packets[phase][bound][id] = p.name.clone();
    }
    let synced = pumbo_data::synced(version)?
        .ok_or_else(|| anyhow::anyhow!("Missing synced data {protocol}"))?;
    let mut full_registry_data = Vec::new();
    if let (Some(recording), Some(registry_id)) = (
        pumbo_data::full_registry_data(version),
        tables.packet_id(
            Phase::Configuration,
            Direction::Clientbound,
            "registry_data",
        ),
    ) {
        let mut r = pumbo_protocol::types::Reader::new(
            recording
                .strip_prefix(b"PUMBOREC1\n")
                .ok_or_else(|| anyhow::anyhow!("Invalid recording"))?,
        );
        while !r.is_empty() {
            let phase = r.u8()?;
            let direction = r.u8()?;
            let id = r.varint()?;
            let len = usize::try_from(r.varint()?)?;
            let payload = r.take(len)?;
            if phase == 3 && direction == 0 && id == registry_id {
                full_registry_data.push(payload.to_vec());
            }
        }
    }
    Ok(mv::VersionData {
        protocol,
        releases: tables.release_names(),
        packets,
        registries: tables
            .registries
            .iter()
            .map(|r| (short(&r.name), r.entries.iter().map(|n| short(n)).collect()))
            .collect(),
        blocks: tables
            .blocks
            .iter()
            .map(|b| mv::Block {
                name: short(&b.name),
                first_state: b.first_state,
                default_offset: b.default_offset,
                properties: b
                    .properties
                    .iter()
                    .map(|p| (p.name.clone(), p.values.clone()))
                    .collect(),
            })
            .collect(),
        synced: mv::Synced {
            registries: synced
                .registries
                .iter()
                .map(|r| (short(&r.name), r.entries.iter().map(|n| short(n)).collect()))
                .collect(),
            tags: synced
                .tags
                .iter()
                .map(|(r, t)| {
                    (
                        short(r),
                        t.iter().map(|(n, ids)| (short(n), ids.clone())).collect(),
                    )
                })
                .collect(),
            features: synced.features.iter().map(|f| short(f)).collect(),
        },
        full_registry_data,
    })
}
pub struct Translation {
    inner: mv::Translator,
}
pub struct Output {
    pub client: Vec<BytesMut>,
    pub server: Vec<BytesMut>,
}
impl Translation {
    pub fn new() -> Result<Self> {
        static TABLES: OnceLock<Arc<mv::Tables>> = OnceLock::new();
        let tables = if let Some(t) = TABLES.get() {
            t.clone()
        } else {
            let t = Arc::new(mv::Tables::new(version_data(774)?, version_data(777)?)?);
            let _ = TABLES.set(t.clone());
            t
        };
        Ok(Self {
            inner: mv::Translator::new(tables),
        })
    }
    pub fn translate(&mut self, p: &[u8], from_server: bool) -> Result<Output> {
        let mut c = Cursor::new(p);
        let id = read_varint(&mut c)?;
        let payload = &p[c.position() as usize..];
        let mut out = mv::Output::default();
        if from_server {
            self.inner.to_client(id, payload, &mut out)
        } else {
            self.inner.to_server(id, payload, &mut out)
        }
        for d in &out.dropped {
            tracing::warn!(phase=?d.phase,direction=?d.bound,id=d.id,"Pumbo translator dropped packet");
        }
        let frames = |v: Vec<(i32, Vec<u8>)>| {
            v.into_iter()
                .map(|(id, data)| {
                    let mut b = packet(id);
                    b.extend_from_slice(&data);
                    b
                })
                .collect()
        };
        Ok(Output {
            client: frames(out.to_client),
            server: frames(out.to_server),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loads_real_774_777_tables() {
        let mut t = Translation::new().unwrap();
        let mut p = packet(4);
        p.extend_from_slice(&42i64.to_be_bytes());
        let out = t.translate(&p, true).unwrap();
        assert_eq!(out.client, vec![p]);
    }
}
