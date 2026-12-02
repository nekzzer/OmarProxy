use crate::protocol::*;
use anyhow::{ensure, Result};
use bytes::BytesMut;
use std::{collections::HashMap, io::Cursor};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Information,
    Brand,
}

#[derive(Default)]
pub struct ClientProfile {
    packets: HashMap<Kind, BytesMut>,
}
impl ClientProfile {
    pub fn observe(&mut self, frame: &[u8], play: bool) -> Result<Option<Kind>> {
        let mut r = Cursor::new(frame);
        let id = read_varint(&mut r)?;
        let start = r.position() as usize;
        let kind = if id == if play { 0x0d } else { 0 } {
            ensure!(frame.len() <= 1024, "Client information too large");
            Kind::Information
        } else if id == if play { 0x15 } else { 2 } {
            if read_string(&mut r, 128)? != "minecraft:brand" {
                return Ok(None);
            }
            read_string(&mut r, 256)?;
            ensure!(r.position() as usize == frame.len(), "Invalid client brand");
            Kind::Brand
        } else {
            return Ok(None);
        };
        let mut canonical = packet(match kind {
            Kind::Information => 0,
            Kind::Brand => 2,
        });
        canonical.extend_from_slice(&frame[start..]);
        self.packets.insert(kind, canonical);
        Ok(Some(kind))
    }
    pub fn configuration(&self) -> Vec<(Kind, BytesMut)> {
        [Kind::Information, Kind::Brand]
            .into_iter()
            .filter_map(|kind| self.packets.get(&kind).map(|p| (kind, p.clone())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_real_payloads_and_latest_settings_without_inventing_a_brand() {
        let mut profile = ClientProfile::default();
        assert!(profile.configuration().is_empty());
        let mut info = packet(0x0d);
        info.extend_from_slice(b"client settings");
        assert_eq!(
            profile.observe(&info, true).unwrap(),
            Some(Kind::Information)
        );
        let mut brand = packet(2);
        write_string(&mut brand, "minecraft:brand");
        write_string(&mut brand, "fabric");
        profile.observe(&brand, false).unwrap();
        let packets = profile.configuration();
        assert_eq!(&packets[0].1[1..], &info[1..]);
        assert_eq!(packets[1].1, brand);
        let mut update = packet(0);
        update.extend_from_slice(b"changed settings");
        profile.observe(&update, false).unwrap();
        assert_eq!(profile.configuration()[0].1, update);
        let mut other = packet(2);
        write_string(&mut other, "example:one_time_message");
        other.extend_from_slice(b"do not replay");
        assert_eq!(profile.observe(&other, false).unwrap(), None);
        assert_eq!(profile.configuration().len(), 2);
    }
    #[test]
    fn packet_ids_match_protocol_tables() {
        use pumbo_protocol::{Direction, Phase, ProtocolVersion};
        let tables = pumbo_data::tables(ProtocolVersion(774)).unwrap();
        for (phase, name, id) in [
            (Phase::Configuration, "client_information", 0),
            (Phase::Configuration, "custom_payload", 2),
            (Phase::Play, "client_information", 0x0d),
            (Phase::Play, "custom_payload", 0x15),
        ] {
            assert_eq!(
                tables.packet_id(phase, Direction::Serverbound, name),
                Some(id)
            );
        }
    }
}
