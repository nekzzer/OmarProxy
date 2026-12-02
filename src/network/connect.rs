use crate::protocol::*;
use anyhow::{bail, ensure, Result};
use bytes::BufMut;
use std::io::Cursor;
use tokio::{
    net::TcpStream,
    time::{timeout, Duration},
};

pub fn destination(input: &str) -> Result<(String, u16)> {
    ensure!(
        !input.is_empty() && input.len() <= 255,
        "Некорректный адрес"
    );
    if let Ok(addr) = input.parse::<std::net::SocketAddr>() {
        ensure!(addr.port() != 0, "Порт должен быть от 1 до 65535");
        return Ok((addr.ip().to_string(), addr.port()));
    }
    if let Ok(ip) = input.parse::<std::net::IpAddr>() {
        return Ok((ip.to_string(), 25565));
    }
    let (host, port) = match input.split_once(':') {
        Some((host, port)) => (
            host,
            port.parse::<u16>()
                .map_err(|_| anyhow::anyhow!("Порт должен быть от 1 до 65535"))?,
        ),
        None => (input, 25565),
    };
    ensure!(port != 0, "Порт должен быть от 1 до 65535");
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
    {
        bail!("Укажи IP или домен без http:// и пути");
    }
    Ok((host.to_owned(), port))
}
pub fn command(cmd: &str, current_name: &str) -> Result<(String, u16, String)> {
    let args: Vec<_> = cmd.split_whitespace().collect();
    ensure!(
        (2..=3).contains(&args.len()),
        "Использование: /connect адрес[:порт] [ник]"
    );
    let name = args.get(2).copied().unwrap_or(current_name);
    ensure!(
        !name.is_empty()
            && name.len() <= 16
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "Некорректный ник"
    );
    let (host, port) = destination(args[1])?;
    Ok((host, port, name.to_owned()))
}

pub async fn open(target: &(String, u16, String)) -> Result<(TcpStream, i32, i32)> {
    let advertised = crate::versions::status(&target.0, target.1).await.ok();
    if let Some(status) = &advertised {
        tracing::info!(host=%target.0, port=target.1, server_version=%status.name, protocol=status.protocol, route=?crate::versions::route(status.protocol), "Backend version detected");
    }
    let protocol = advertised
        .as_ref()
        .map(|s| s.protocol)
        .filter(|p| crate::versions::player_supported(*p))
        .unwrap_or(crate::versions::CLIENT_PROTOCOL);
    crate::translation::Backend::for_protocol(protocol)?;
    timeout(Duration::from_secs(10), async {
        let (host,port,name)=target;
        let mut stream=TcpStream::connect((host.as_str(),*port)).await
            .map_err(|e| anyhow::anyhow!("Не удалось подключиться к {host}:{port}: {e}"))?;
        stream.set_nodelay(true)?;
        let mut b=packet(0); write_varint(&mut b,protocol); write_string(&mut b,host); b.put_u16(*port); write_varint(&mut b,2);
        send(&mut stream,&b,-1).await?;
        send(&mut stream,&crate::versions::login_start(protocol,name),-1).await?;
        let mut compression=-1;
        loop {
            let b=read_packet(&mut stream,compression).await?;
            let mut c=Cursor::new(b.as_ref());
            match read_varint(&mut c)? {
                0=>{
                    let reason=login_reason(&read_string(&mut c,32767)?);
                    if let Some(status)=&advertised {
                        if status.protocol!=protocol {
                            bail!("Сервер {} (протокол {}) отклонил вход 1.21.11. Нативный перевод этой версии ещё не реализован. Ответ: {}",status.name,status.protocol,reason);
                        }
                    }
                    bail!("Сервер отклонил вход: {reason}");
                },
                1=>bail!("Сервер требует авторизацию Minecraft (online-mode). Поддерживается offline-mode"),
                2=>return Ok((stream,compression,protocol)),
                3=>{compression=read_varint(&mut c)?;ensure!(compression>=0,"Invalid compression");},
                4=>{let transaction=read_varint(&mut c)?;let mut reply=packet(2);write_varint(&mut reply,transaction);reply.put_u8(0);send(&mut stream,&reply,compression).await?;},
                5=>{let key=read_string(&mut c,32767)?;let mut reply=packet(4);write_string(&mut reply,&key);reply.put_u8(0);send(&mut stream,&reply,compression).await?;},
                _=>bail!("Неподдерживаемый login packet"),
            }
        }
    }).await.map_err(|_| anyhow::anyhow!("Сервер {}:{} не завершил вход за 10 секунд", target.0, target.1))?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        assert_eq!(
            destination("mc.example.org").unwrap(),
            ("mc.example.org".into(), 25565)
        );
        assert_eq!(
            destination("127.0.0.1:25566").unwrap(),
            ("127.0.0.1".into(), 25566)
        );
        assert_eq!(destination("[::1]:25566").unwrap(), ("::1".into(), 25566));
        for s in ["", "https://example.org", "host:0", "host:65536", "host:no"] {
            assert!(destination(s).is_err());
        }
    }
    #[test]
    fn nick_not_silently_ignored() {
        assert!(command("connect localhost", "Omar").is_ok());
        assert!(command("connect localhost Omar", "Omar").is_ok());
        assert_eq!(
            command("connect localhost Other", "Omar").unwrap().2,
            "Other"
        );
    }
}
