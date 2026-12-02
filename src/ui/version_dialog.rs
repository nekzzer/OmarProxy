use super::packet_handler;
use bytes::BytesMut;

fn parse(value: &str) -> Option<(&'static str, i32)> {
    crate::versions::parse(value).filter(|(_, p)| crate::versions::bots_supported(*p))
}

pub fn handle(cmd: &str, owner: &str) -> Option<BytesMut> {
    let mut parts = cmd.split_whitespace();
    if parts.next()? != "version" {
        return None;
    }
    let Some(value) = parts.next() else {
        let protocol = crate::bots::settings::get(owner).protocol;
        let name = protocol
            .and_then(|protocol| parse(&protocol.to_string()))
            .map(|(name, _)| name)
            .unwrap_or("авто");
        let available = crate::versions::supported_labels(crate::versions::bots_supported).join(", ");
        return Some(packet_handler::chat(&format!(
            "§bВерсия новых ботов: §f{name}\n§7Смена: §f/version 1.16.5 §7или §f/version auto\n§8Доступно: {available}"
        )));
    };
    if parts.next().is_some() {
        return Some(packet_handler::chat(
            "§7Использование: /version <версия> или /version auto",
        ));
    }
    if value.eq_ignore_ascii_case("auto") || value == "авто" {
        crate::bots::settings::set_protocol(owner, None);
        return Some(packet_handler::chat(
            "§aВерсия новых ботов: §fавто§a. Версия определится при подключении.",
        ));
    }
    let Some((name, protocol)) = parse(value) else {
        return Some(packet_handler::chat(
            "§cТакая версия не поддерживается. §7Пример: /version 1.16.5 или /version auto",
        ));
    };
    crate::bots::settings::set_protocol(owner, Some(protocol));
    Some(packet_handler::chat(&format!(
        "§aВерсия новых ботов: §f{name} §8(протокол {protocol})\n§7Применится к следующему /bots connect."
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::read_varint;
    use std::io::Cursor;

    #[test]
    fn versions_have_exact_protocols() {
        for (name, protocol) in [
            ("1.8.9", 47),
            ("1.12.1", 338),
            ("1.12.2", 340),
            ("1.16.2", 751),
            ("1.16.3", 753),
            ("1.16.4", 754),
            ("1.16.5", 754),
            ("1.21.11", 774),
            ("26.1", 775),
            ("26.2", 776),
            ("26.3", 777),
        ] {
            assert_eq!(parse(name), Some((parse(name).unwrap().0, protocol)));
        }
        assert_eq!(parse("1.21.4"), Some(("1.21.4", 769)));
        for name in ["26.4", ""] {
            assert!(parse(name).is_none());
        }
    }

    #[test]
    fn command_changes_only_the_owners_next_bots() {
        let owner = "version_command_owner";
        let other = "version_command_other";
        let packet = handle("version 1.16.5", owner).unwrap();
        let mut cursor = Cursor::new(packet.as_ref());
        assert_eq!(read_varint(&mut cursor).unwrap(), 0x77);
        assert_eq!(crate::bots::settings::get(owner).protocol, Some(754));
        assert_eq!(crate::bots::settings::get(other).protocol, None);
        handle("version auto", owner);
        assert_eq!(crate::bots::settings::get(owner).protocol, None);
        assert!(handle("version", owner).is_some());
        assert!(handle("versions", owner).is_none());
        crate::bots::settings::forget(owner);
        crate::bots::settings::forget(other);
    }
}
