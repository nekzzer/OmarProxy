
use anyhow::{anyhow, Result};
use pumbo_data::Tables;
use pumbo_protocol::ProtocolVersion;
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Mutex, OnceLock};

type Files = (&'static [u8], &'static [u8], &'static [u8]);

fn generated(protocol: i32) -> Option<Files> {
    match protocol {
        393 => Some((
            include_bytes!("../../assets/versions/393/meta.txt.gz"),
            include_bytes!("../../assets/versions/393/registries.txt.gz"),
            include_bytes!("../../assets/versions/393/blocks.txt.gz"),
        )),
        401 => Some((
            include_bytes!("../../assets/versions/401/meta.txt.gz"),
            include_bytes!("../../assets/versions/401/registries.txt.gz"),
            include_bytes!("../../assets/versions/401/blocks.txt.gz"),
        )),
        404 => Some((
            include_bytes!("../../assets/versions/404/meta.txt.gz"),
            include_bytes!("../../assets/versions/404/registries.txt.gz"),
            include_bytes!("../../assets/versions/404/blocks.txt.gz"),
        )),
        477 => Some((
            include_bytes!("../../assets/versions/477/meta.txt.gz"),
            include_bytes!("../../assets/versions/477/registries.txt.gz"),
            include_bytes!("../../assets/versions/477/blocks.txt.gz"),
        )),
        480 => Some((
            include_bytes!("../../assets/versions/480/meta.txt.gz"),
            include_bytes!("../../assets/versions/480/registries.txt.gz"),
            include_bytes!("../../assets/versions/480/blocks.txt.gz"),
        )),
        485 => Some((
            include_bytes!("../../assets/versions/485/meta.txt.gz"),
            include_bytes!("../../assets/versions/485/registries.txt.gz"),
            include_bytes!("../../assets/versions/485/blocks.txt.gz"),
        )),
        490 => Some((
            include_bytes!("../../assets/versions/490/meta.txt.gz"),
            include_bytes!("../../assets/versions/490/registries.txt.gz"),
            include_bytes!("../../assets/versions/490/blocks.txt.gz"),
        )),
        498 => Some((
            include_bytes!("../../assets/versions/498/meta.txt.gz"),
            include_bytes!("../../assets/versions/498/registries.txt.gz"),
            include_bytes!("../../assets/versions/498/blocks.txt.gz"),
        )),
        573 => Some((
            include_bytes!("../../assets/versions/573/meta.txt.gz"),
            include_bytes!("../../assets/versions/573/registries.txt.gz"),
            include_bytes!("../../assets/versions/573/blocks.txt.gz"),
        )),
        575 => Some((
            include_bytes!("../../assets/versions/575/meta.txt.gz"),
            include_bytes!("../../assets/versions/575/registries.txt.gz"),
            include_bytes!("../../assets/versions/575/blocks.txt.gz"),
        )),
        578 => Some((
            include_bytes!("../../assets/versions/578/meta.txt.gz"),
            include_bytes!("../../assets/versions/578/registries.txt.gz"),
            include_bytes!("../../assets/versions/578/blocks.txt.gz"),
        )),
        735 => Some((
            include_bytes!("../../assets/versions/735/meta.txt.gz"),
            include_bytes!("../../assets/versions/735/registries.txt.gz"),
            include_bytes!("../../assets/versions/735/blocks.txt.gz"),
        )),
        736 => Some((
            include_bytes!("../../assets/versions/736/meta.txt.gz"),
            include_bytes!("../../assets/versions/736/registries.txt.gz"),
            include_bytes!("../../assets/versions/736/blocks.txt.gz"),
        )),
        751 => Some((
            include_bytes!("../../assets/versions/751/meta.txt.gz"),
            include_bytes!("../../assets/versions/751/registries.txt.gz"),
            include_bytes!("../../assets/versions/751/blocks.txt.gz"),
        )),
        753 => Some((
            include_bytes!("../../assets/versions/753/meta.txt.gz"),
            include_bytes!("../../assets/versions/753/registries.txt.gz"),
            include_bytes!("../../assets/versions/753/blocks.txt.gz"),
        )),
        754 => Some((
            include_bytes!("../../assets/versions/754/meta.txt.gz"),
            include_bytes!("../../assets/versions/754/registries.txt.gz"),
            include_bytes!("../../assets/versions/754/blocks.txt.gz"),
        )),
        755 => Some((
            include_bytes!("../../assets/versions/755/meta.txt.gz"),
            include_bytes!("../../assets/versions/755/registries.txt.gz"),
            include_bytes!("../../assets/versions/755/blocks.txt.gz"),
        )),
        756 => Some((
            include_bytes!("../../assets/versions/756/meta.txt.gz"),
            include_bytes!("../../assets/versions/756/registries.txt.gz"),
            include_bytes!("../../assets/versions/756/blocks.txt.gz"),
        )),
        757 => Some((
            include_bytes!("../../assets/versions/757/meta.txt.gz"),
            include_bytes!("../../assets/versions/757/registries.txt.gz"),
            include_bytes!("../../assets/versions/757/blocks.txt.gz"),
        )),
        758 => Some((
            include_bytes!("../../assets/versions/758/meta.txt.gz"),
            include_bytes!("../../assets/versions/758/registries.txt.gz"),
            include_bytes!("../../assets/versions/758/blocks.txt.gz"),
        )),
        759 => Some((
            include_bytes!("../../assets/versions/759/meta.txt.gz"),
            include_bytes!("../../assets/versions/759/registries.txt.gz"),
            include_bytes!("../../assets/versions/759/blocks.txt.gz"),
        )),
        760 => Some((
            include_bytes!("../../assets/versions/760/meta.txt.gz"),
            include_bytes!("../../assets/versions/760/registries.txt.gz"),
            include_bytes!("../../assets/versions/760/blocks.txt.gz"),
        )),
        761 => Some((
            include_bytes!("../../assets/versions/761/meta.txt.gz"),
            include_bytes!("../../assets/versions/761/registries.txt.gz"),
            include_bytes!("../../assets/versions/761/blocks.txt.gz"),
        )),
        762 => Some((
            include_bytes!("../../assets/versions/762/meta.txt.gz"),
            include_bytes!("../../assets/versions/762/registries.txt.gz"),
            include_bytes!("../../assets/versions/762/blocks.txt.gz"),
        )),
        763 => Some((
            include_bytes!("../../assets/versions/763/meta.txt.gz"),
            include_bytes!("../../assets/versions/763/registries.txt.gz"),
            include_bytes!("../../assets/versions/763/blocks.txt.gz"),
        )),
        764 => Some((
            include_bytes!("../../assets/versions/764/meta.txt.gz"),
            include_bytes!("../../assets/versions/764/registries.txt.gz"),
            include_bytes!("../../assets/versions/764/blocks.txt.gz"),
        )),
        765 => Some((
            include_bytes!("../../assets/versions/765/meta.txt.gz"),
            include_bytes!("../../assets/versions/765/registries.txt.gz"),
            include_bytes!("../../assets/versions/765/blocks.txt.gz"),
        )),
        766 => Some((
            include_bytes!("../../assets/versions/766/meta.txt.gz"),
            include_bytes!("../../assets/versions/766/registries.txt.gz"),
            include_bytes!("../../assets/versions/766/blocks.txt.gz"),
        )),
        _ => None,
    }
}

fn gunzip(b: &[u8]) -> Result<String> {
    let mut s = String::new();
    flate2::read::GzDecoder::new(b).read_to_string(&mut s)?;
    Ok(s)
}

pub fn has(protocol: i32) -> bool {
    generated(protocol).is_some() || pumbo_data::tables(ProtocolVersion(protocol)).is_ok()
}

pub fn get(protocol: i32) -> Result<&'static Tables> {
    if let Ok(t) = pumbo_data::tables(ProtocolVersion(protocol)) {
        return Ok(t);
    }
    static CACHE: OnceLock<Mutex<HashMap<i32, &'static Tables>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(t) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&protocol) {
        return Ok(t);
    }
    let (meta, registries, blocks) = generated(protocol).ok_or_else(|| anyhow!("No tables for protocol {protocol}"))?;
    let t = Tables::parse(&gunzip(meta)?, "", &gunzip(registries)?, &gunzip(blocks)?)
        .map_err(|e| anyhow!("tables {protocol}: {e}"))?;
    let t: &'static Tables = Box::leak(Box::new(t));
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(protocol, t);
    Ok(t)
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_tables_parse() {
        for p in [477, 754, 758, 763, 765, 766] {
            let t = super::get(p).unwrap();
            assert!(t.registry("item").is_some_and(|r| r.len() > 500), "{p}");
            assert!(t.block("stone").is_some());
        }
    }
}
