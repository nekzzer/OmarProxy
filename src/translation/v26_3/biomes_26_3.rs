use crate::{
    nbt::Tag,
    registries_26_3::{client_registries, Entry, Registry},
    registry_map::RegistryMap,
};
use anyhow::{ensure, Result};
fn fields(tag: &Tag) -> Result<&Vec<(Vec<u8>, Tag)>> {
    if let Tag::Compound(v) = tag {
        Ok(v)
    } else {
        anyhow::bail!("Biome value is not compound")
    }
}
fn replace(fields: &mut Vec<(Vec<u8>, Tag)>, key: &[u8], value: Tag) {
    if let Some((_, v)) = fields.iter_mut().find(|(k, _)| k == key) {
        *v = value
    } else {
        fields.push((key.to_vec(), value))
    }
}
pub struct Biomes {
    pub registry: Registry,
    pub mapping: RegistryMap,
    pub downgraded: Vec<String>,
}
pub fn translate(source: &Registry) -> Result<Biomes> {
    ensure!(
        source.name == "minecraft:worldgen/biome",
        "Not a biome registry"
    );
    let templates = client_registries()?
        .into_iter()
        .find(|r| r.name == source.name)
        .ok_or_else(|| anyhow::anyhow!("Missing biome templates"))?;
    let mut entries = Vec::new();
    let mut downgraded = Vec::new();
    for entry in &source.entries {
        let template = templates
            .entries
            .iter()
            .find(|t| t.key == entry.key)
            .ok_or_else(|| anyhow::anyhow!("No 1.21.11 biome equivalent: {}", entry.key))?;
        let source_tag = entry
            .value
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Missing biome value"))?;
        let original = fields(source_tag)?;
        let mut target = fields(template.value.as_ref().unwrap())?.clone();
        for key in [b"temperature".as_slice(), b"downfall", b"has_precipitation"] {
            let value = &original
                .iter()
                .find(|(k, _)| k == key)
                .ok_or_else(|| anyhow::anyhow!("Missing biome climate field"))?
                .1;
            match (key, value) {
                (b"has_precipitation", Tag::Byte(0 | 1)) => {}
                (b"temperature" | b"downfall", Tag::Float(bits)) => {
                    ensure!(f32::from_bits(*bits).is_finite(), "Nonfinite climate")
                }
                _ => anyhow::bail!("Unsupported climate field type"),
            }
            replace(&mut target, key, value.clone());
        }
        if let Some((_, effects)) = original.iter().find(|(k, _)| k == b"effects") {
            let effects = fields(effects)?;
            let mut output = target
                .iter()
                .find(|(k, _)| k == b"effects")
                .map(|(_, t)| fields(t).cloned())
                .transpose()?
                .unwrap_or_default();
            for (key, value) in effects {
                if matches!(
                    key.as_slice(),
                    b"water_color" | b"grass_color" | b"foliage_color" | b"dry_foliage_color"
                ) {
                    let Tag::String(color) = value else {
                        anyhow::bail!("Unsupported biome color encoding")
                    };
                    ensure!(
                        color.len() == 7
                            && color[0] == b'#'
                            && color[1..].iter().all(u8::is_ascii_hexdigit),
                        "Invalid biome color"
                    );
                    replace(&mut output, key, value.clone());
                }
            }
            replace(&mut target, b"effects", Tag::Compound(output));
        }
        let converted = Tag::Compound(target);
        if &converted != source_tag {
            downgraded.push(entry.key.clone());
        }
        entries.push(Entry {
            key: entry.key.clone(),
            value: Some(converted),
        });
    }
    let keys = entries.iter().map(|e| e.key.clone()).collect::<Vec<_>>();
    let mapping = RegistryMap::build(&keys, &keys)?;
    Ok(Biomes {
        registry: Registry {
            name: source.name.clone(),
            entries,
        },
        mapping,
        downgraded,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Registry {
        client_registries()
            .unwrap()
            .into_iter()
            .find(|r| r.name == "minecraft:worldgen/biome")
            .unwrap()
    }
    #[test]
    fn preserves_reordered_ids() {
        let mut r = fixture();
        r.entries.reverse();
        let b = translate(&r).unwrap();
        assert_eq!(
            b.registry
                .entries
                .iter()
                .map(|e| &e.key)
                .collect::<Vec<_>>(),
            r.entries.iter().map(|e| &e.key).collect::<Vec<_>>()
        );
        assert!(b
            .mapping
            .to_client
            .iter()
            .enumerate()
            .all(|(i, n)| i as i32 == *n));
    }
    #[test]
    fn new_biome_not_silently_plains() {
        let mut r = fixture();
        r.entries[0].key = "minecraft:unknown_future_biome".into();
        assert!(translate(&r).is_err());
    }
    #[test]
    fn server_attributes_are_not_blindly_forwarded() {
        let mut r = fixture();
        if let Some(Tag::Compound(f)) = &mut r.entries[0].value {
            replace(f, b"future_field", Tag::Int(12));
        }
        let b = translate(&r).unwrap();
        assert!(b.downgraded.contains(&r.entries[0].key));
        assert!(!fields(b.registry.entries[0].value.as_ref().unwrap())
            .unwrap()
            .iter()
            .any(|(k, _)| k == b"future_field"));
    }
}
