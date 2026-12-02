pub mod pumbo;
pub mod registry_map;
pub mod registry_tags;
pub mod schema;
pub mod legacy_ids;
pub mod tables;
pub mod v1_16_5;
pub mod v1_21_4;
pub mod v26_3;
pub mod versions;

use anyhow::Result;
use bytes::BytesMut;

#[derive(Default)]
pub struct Frames {
    pub client: Vec<BytesMut>,
    pub server: Vec<BytesMut>,
    pub deferred: Vec<BytesMut>,
}

pub enum Backend {
    Pumbo(Box<pumbo::Translation>),
    Legacy(Box<v1_16_5::Translation>),
    Modern(Box<v1_21_4::backend_1_21_4::Translation>),
}

impl Backend {
    pub fn supports(protocol: i32) -> bool {
        matches!(protocol, 751 | 753 | 777 | v1_16_5::PROTOCOL) || v1_21_4::backend_1_21_4::supports(protocol)
    }

    pub fn for_protocol(protocol: i32) -> Result<Option<Self>> {
        Ok(match protocol {
            777 => Some(Self::Pumbo(Box::new(pumbo::Translation::new()?))),
            751 | 753 | v1_16_5::PROTOCOL => Some(Self::Legacy(Box::new(v1_16_5::Translation::new()?))),
            p if v1_21_4::backend_1_21_4::supports(p) => Some(Self::Modern(Box::new(
                v1_21_4::backend_1_21_4::Translation::new(p)?,
            ))),
            _ => None,
        })
    }

    pub fn translate(&mut self, p: &[u8], from_server: bool) -> Result<Frames> {
        Ok(match self {
            Self::Pumbo(t) => {
                let out = t.translate(p, from_server)?;
                Frames {
                    client: out.client,
                    server: out.server,
                    deferred: Vec::new(),
                }
            }
            Self::Legacy(t) => {
                let out = t.translate(p, from_server)?;
                Frames {
                    client: out.client,
                    server: out.server,
                    deferred: out.deferred,
                }
            }
            Self::Modern(t) => {
                let out = t.translate(p, from_server)?;
                Frames {
                    client: out.client,
                    server: out.server,
                    deferred: out.deferred,
                }
            }
        })
    }
}

pub fn skips_configuration(protocol: i32) -> bool {
    protocol < 764
}
