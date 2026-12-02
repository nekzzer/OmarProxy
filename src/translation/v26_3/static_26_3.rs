use crate::registry_map::RegistryMap;
use std::sync::OnceLock;
pub struct StaticMaps {
    pub blocks: RegistryMap,
    pub items: RegistryMap,
}
pub fn mappings() -> &'static StaticMaps {
    static DATA: OnceLock<StaticMaps> = OnceLock::new();
    DATA.get_or_init(|| {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../assets/mappings-26.3.json"))
                .expect("Generated map JSON");
        let array = |direction: &str, kind: &str| {
            data[direction][kind]
                .as_array()
                .expect("Mapping array")
                .iter()
                .map(|n| i32::try_from(n.as_i64().expect("ID")).expect("ID range"))
                .collect()
        };
        let registry = |kind: &str| RegistryMap {
            to_client: array("26.3->1.21.11", kind),
            to_server: array("1.21.11->26.3", kind),
        };
        StaticMaps {
            blocks: registry("blocks"),
            items: registry("items"),
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_counts() {
        let m = mappings();
        assert_eq!(m.blocks.to_client.len(), 35723);
        assert_eq!(m.items.to_client.len(), 1658);
        assert_eq!(m.blocks.to_client.iter().filter(|n| **n < 0).count(), 6052);
        assert_eq!(m.items.to_client.iter().filter(|n| **n < 0).count(), 153);
    }
    #[test]
    fn old_ids_roundtrip() {
        for map in [&mappings().blocks, &mappings().items] {
            for (old, new) in map.to_server.iter().enumerate() {
                assert!(*new >= 0);
                assert_eq!(map.to_client[*new as usize], old as i32);
            }
        }
    }
    #[test]
    fn air_stays_air() {
        assert_eq!(mappings().blocks.to_client[0], 0);
    }
    #[test]
    fn real_maps_convert_air_section() {
        let maps = mappings();
        assert_eq!(
            &crate::sections_26_3::sections(&[0; 8], 1, &maps.blocks.to_client, &[40]).unwrap()[..],
            &[0, 0, 0, 0, 0, 40]
        );
    }
}
