use crate::protocol::*;
use anyhow::{ensure, Result};
use bytes::BufMut;
use std::io::Cursor;
use tokio::{
    net::TcpStream,
    time::{timeout, Duration},
};

pub const CLIENT_PROTOCOL: i32 = 774;

pub const RELEASES: &[(&[&str], i32, &str)] = &[
    (&["1.7.2", "1.7.4", "1.7.5"], 4, "1.7.2-1.7.5"),
    (&["1.7", "1.7.6", "1.7.7", "1.7.8", "1.7.9", "1.7.10", "1.7.x"], 5, "1.7.6-1.7.10"),
    (&["1.8", "1.8.8", "1.8.9", "1.8.x"], 47, "1.8.x"),
    (&["1.9"], 107, "1.9"),
    (&["1.9.1"], 108, "1.9.1"),
    (&["1.9.2"], 109, "1.9.2"),
    (&["1.9.3", "1.9.4"], 110, "1.9.3/4"),
    (&["1.10", "1.10.1", "1.10.2", "1.10.x"], 210, "1.10.x"),
    (&["1.11"], 315, "1.11"),
    (&["1.11.1", "1.11.2"], 316, "1.11.1/2"),
    (&["1.12"], 335, "1.12"),
    (&["1.12.1"], 338, "1.12.1"),
    (&["1.12.2"], 340, "1.12.2"),
    (&["1.13"], 393, "1.13"),
    (&["1.13.1"], 401, "1.13.1"),
    (&["1.13.2"], 404, "1.13.2"),
    (&["1.14"], 477, "1.14"),
    (&["1.14.1"], 480, "1.14.1"),
    (&["1.14.2"], 485, "1.14.2"),
    (&["1.14.3"], 490, "1.14.3"),
    (&["1.14.4"], 498, "1.14.4"),
    (&["1.15"], 573, "1.15"),
    (&["1.15.1"], 575, "1.15.1"),
    (&["1.15.2"], 578, "1.15.2"),
    (&["1.16"], 735, "1.16"),
    (&["1.16.1"], 736, "1.16.1"),
    (&["1.16.2"], 751, "1.16.2"),
    (&["1.16.3"], 753, "1.16.3"),
    (&["1.16.4", "1.16.5", "1.16.x"], 754, "1.16.4/5"),
    (&["1.17"], 755, "1.17"),
    (&["1.17.1"], 756, "1.17.1"),
    (&["1.18", "1.18.1"], 757, "1.18/1.18.1"),
    (&["1.18.2"], 758, "1.18.2"),
    (&["1.19"], 759, "1.19"),
    (&["1.19.1", "1.19.2"], 760, "1.19.1/2"),
    (&["1.19.3"], 761, "1.19.3"),
    (&["1.19.4"], 762, "1.19.4"),
    (&["1.20", "1.20.1"], 763, "1.20/1.20.1"),
    (&["1.20.2"], 764, "1.20.2"),
    (&["1.20.3", "1.20.4"], 765, "1.20.3/4"),
    (&["1.20.5", "1.20.6"], 766, "1.20.5/6"),
    (&["1.21", "1.21.1"], 767, "1.21/1.21.1"),
    (&["1.21.2", "1.21.3"], 768, "1.21.2/3"),
    (&["1.21.4"], 769, "1.21.4"),
    (&["1.21.5"], 770, "1.21.5"),
    (&["1.21.6"], 771, "1.21.6"),
    (&["1.21.7", "1.21.8"], 772, "1.21.7/8"),
    (&["1.21.9", "1.21.10"], 773, "1.21.9/10"),
    (&["1.21.11"], 774, "1.21.11"),
    (&["26.1", "26.1.1", "26.1.2", "26.1.x"], 775, "26.1.x"),
    (&["26.2"], 776, "26.2"),
    (&["26.3"], 777, "26.3"),
];

pub fn login_start(protocol: i32, name: &str) -> bytes::BytesMut {
    let mut uuid = md5::compute(format!("OfflinePlayer:{name}")).0;
    uuid[6] = (uuid[6] & 0x0f) | 0x30;
    uuid[8] = (uuid[8] & 0x3f) | 0x80;
    let mut b = packet(0);
    write_string(&mut b, name);
    match protocol {
        759 => b.put_u8(0),
        760 => {
            b.put_u8(0);
            b.put_u8(1);
            b.extend_from_slice(&uuid);
        }
        761..=763 => {
            b.put_u8(1);
            b.extend_from_slice(&uuid);
        }
        p if p >= 764 => b.extend_from_slice(&uuid),
        _ => {}
    }
    b
}

pub fn label(protocol: i32) -> Option<&'static str> {
    RELEASES.iter().find(|r| r.1 == protocol).map(|r| r.2)
}

pub fn parse(value: &str) -> Option<(&'static str, i32)> {
    let value = value.trim().to_ascii_lowercase();
    if let Ok(n) = value.parse::<i32>() {
        return label(n).map(|l| (l, n));
    }
    RELEASES
        .iter()
        .find(|r| r.0.contains(&value.as_str()))
        .map(|r| (r.2, r.1))
}

pub fn player_supported(protocol: i32) -> bool {
    protocol == CLIENT_PROTOCOL || crate::translation::Backend::supports(protocol)
}

pub fn bots_supported(protocol: i32) -> bool {
    matches!(protocol, 47 | 338 | 340 | 751 | 753 | 754 | 774 | 775 | 776 | 777)
        || crate::translation::Backend::supports(protocol)
}

pub fn supported_labels(f: fn(i32) -> bool) -> Vec<&'static str> {
    RELEASES.iter().filter(|r| f(r.1)).map(|r| r.2).collect()
}
#[derive(Debug, PartialEq)]
pub enum Route {
    Native,
    TranslationRequired(&'static str),
    Unknown,
}
pub fn route(protocol: i32) -> Route {
    match protocol {
        774 => Route::Native,
        754 => Route::TranslationRequired("1.16.5"),
        769 => Route::TranslationRequired("1.21.4"),
        777 => Route::TranslationRequired("26.3"),
        _ => Route::Unknown,
    }
}
#[derive(Debug)]
pub struct Status {
    pub name: String,
    pub protocol: i32,
}
pub fn parse_status(json: &str) -> Result<Status> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let version = &v["version"];
    let number = version["protocol"]
        .as_i64()
        .ok_or_else(|| anyhow::anyhow!("Missing protocol"))?;
    Ok(Status {
        name: version["name"].as_str().unwrap_or("unknown").to_owned(),
        protocol: number.try_into()?,
    })
}
pub async fn status(host: &str, port: u16) -> Result<Status> {
    timeout(Duration::from_secs(3), async {
        let mut stream = TcpStream::connect((host, port)).await?;
        let mut handshake = packet(0);
        write_varint(&mut handshake, CLIENT_PROTOCOL);
        write_string(&mut handshake, host);
        handshake.put_u16(port);
        write_varint(&mut handshake, 1);
        send(&mut stream, &handshake, -1).await?;
        send(&mut stream, &packet(0), -1).await?;
        let response = read_packet(&mut stream, -1).await?;
        let mut c = Cursor::new(response.as_ref());
        ensure!(read_varint(&mut c)? == 0, "Expected status response");
        parse_status(&read_string(&mut c, 32767)?)
    })
    .await?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_are_honest() {
        assert_eq!(route(774), Route::Native);
        assert_eq!(route(754), Route::TranslationRequired("1.16.5"));
        assert_eq!(route(769), Route::TranslationRequired("1.21.4"));
        assert_eq!(route(777), Route::TranslationRequired("26.3"));
    }
    #[test]
    fn status_validation() {
        assert_eq!(
            parse_status(r#"{"version":{"name":"1.21.4","protocol":769}}"#)
                .unwrap()
                .protocol,
            769
        );
        assert!(parse_status("{}").is_err());
        assert!(parse_status(r#"{"version":{"protocol":999999999999}}"#).is_err());
    }
}
