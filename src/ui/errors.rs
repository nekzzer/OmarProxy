
pub fn describe(error: &anyhow::Error) -> String {
    humanize(&format!("{error:#}"))
}

pub fn humanize(raw: &str) -> String {
    let parts: Vec<&str> = raw
        .split(": ")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let part = parts[i];
        let next = parts.get(i + 1).copied().unwrap_or("");
        if part == "SOCKS" && next == "подключение не удалось" {
            push(&mut out, "ни один SOCKS-прокси не подключился");
            i += 2;
            continue;
        }
        if is_elapsed(next) {
            if let Some(text) = timeout_context(part) {
                push(&mut out, text);
                i += 2;
                continue;
            }
        }
        push(&mut out, &translate(part));
        i += 1;
    }
    if out.is_empty() {
        return "неизвестная ошибка".into();
    }
    out.join(": ")
}

fn push(out: &mut Vec<String>, text: &str) {
    if out.last().map(String::as_str) != Some(text) {
        out.push(text.to_string());
    }
}

fn is_elapsed(part: &str) -> bool {
    part == "deadline has elapsed"
}

fn timeout_context(part: &str) -> Option<&'static str> {
    Some(match part {
        "тайм-аут входа" => "сервер не пустил за 20 с (антибот, очередь или сервер завис)",
        "TCP timeout" => "сервер не отвечает (нет TCP-соединения за 10 с)",
        "SOCKS CONNECT timeout" => "SOCKS-прокси не ответил вовремя",
        "SOCKS status timeout" => "сервер не ответил на пинг через SOCKS",
        _ => return None,
    })
}

fn translate(part: &str) -> String {
    let lower = part.to_ascii_lowercase();
    let known: &[(&str, &str)] = &[
        (
            "unexpected end of file",
            "сервер оборвал соединение (закрыл сокет без причины: антибот, бан IP, перегруз или неверная версия)",
        ),
        (
            "early eof",
            "соединение оборвалось посреди пакета (сервер или прокси закрыл сокет)",
        ),
        ("deadline has elapsed", "нет ответа вовремя (тайм-аут)"),
        (
            "connection refused",
            "подключение отклонено: порт закрыт, сервер выключен или адрес неверный",
        ),
        ("connection reset", "сервер сбросил соединение"),
        ("connection aborted", "соединение прервано"),
        ("broken pipe", "соединение уже закрыто другой стороной"),
        ("network is unreachable", "сеть недоступна, проверь интернет"),
        ("no route to host", "нет маршрута до сервера"),
        ("host is unreachable", "сервер недоступен по сети"),
        ("failed to lookup address", "домен не найден (ошибка DNS)"),
        ("name or service not known", "домен не найден (ошибка DNS)"),
        ("timed out", "нет ответа вовремя (тайм-аут)"),
        ("invalid utf-8", "сервер прислал битый текст"),
        ("expected handshake", "клиент прислал не Minecraft-рукопожатие"),
        ("socks5 invalid reply", "прокси ответил не по протоколу SOCKS5"),
        ("socks4 invalid reply", "прокси ответил не по протоколу SOCKS4"),
        ("socks5 invalid address", "прокси прислал неверный адрес"),
    ];
    for (needle, text) in known {
        if lower.contains(needle) {
            return (*text).to_string();
        }
    }
    if let Some(text) = socks_rejected(part) {
        return text;
    }
    if let Some(text) = minecraft_reason(part) {
        return text.to_string();
    }
    part.to_string()
}

fn socks_rejected(part: &str) -> Option<String> {
    let rest = part.strip_prefix("SOCKS")?;
    let (version, code) = rest.split_once(" CONNECT rejected, code=")?;
    let code: u8 = code.trim().parse().ok()?;
    let meaning = match (version, code) {
        ("5", 1) => "общий сбой прокси",
        ("5", 2) => "прокси запрещает это подключение",
        ("5", 3) => "у прокси нет сети",
        ("5", 4) => "прокси не видит сервер",
        ("5", 5) => "сервер отклонил подключение от прокси",
        ("5", 6) => "тайм-аут на стороне прокси",
        ("4", 91) => "прокси отклонил запрос",
        _ => "прокси отказал",
    };
    Some(format!("SOCKS{version}: {meaning} (код {code})"))
}

pub fn minecraft_reason(key: &str) -> Option<&'static str> {
    Some(match key.trim() {
        "multiplayer.disconnect.banned" => "бан на сервере",
        "multiplayer.disconnect.banned_ip.reason" | "multiplayer.disconnect.banned_ip" => {
            "бан по IP"
        }
        "multiplayer.disconnect.banned.reason" => "бан на сервере",
        "multiplayer.disconnect.server_shutdown" => "сервер выключается",
        "multiplayer.disconnect.server_full" => "сервер заполнен",
        "multiplayer.disconnect.not_whitelisted" => "нет в вайтлисте",
        "multiplayer.disconnect.duplicate_login" => "кто-то зашёл с этим ником",
        "multiplayer.disconnect.kicked" => "кикнул оператор",
        "multiplayer.disconnect.idling" => "кик за AFK",
        "multiplayer.disconnect.flying" => "кик за полёт",
        "multiplayer.disconnect.invalid_player_movement" => "кик за неверное движение",
        "multiplayer.disconnect.outdated_client" => "старая версия клиента",
        "multiplayer.disconnect.incompatible" => "несовместимая версия клиента",
        "multiplayer.disconnect.unverified_username" => "сервер требует лицензию",
        "multiplayer.disconnect.name_taken" => "ник занят",
        "disconnect.timeout" => "тайм-аут: сервер долго не получал ответ",
        "disconnect.closed" => "сервер закрыл соединение",
        "disconnect.endOfStream" => "сервер оборвал соединение",
        _ => return None,
    })
}

pub fn is_disconnect(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|e| {
            matches!(
                e.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::BrokenPipe
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_common_errors() {
        assert!(humanize("unexpected end of file").starts_with("сервер оборвал соединение"));
        assert_eq!(
            humanize("тайм-аут входа: deadline has elapsed"),
            "сервер не пустил за 20 с (антибот, очередь или сервер завис)"
        );
        assert_eq!(
            humanize("SOCKS: подключение не удалось: SOCKS CONNECT timeout: deadline has elapsed"),
            "ни один SOCKS-прокси не подключился: SOCKS-прокси не ответил вовремя"
        );
        assert_eq!(
            humanize("SOCKS: подключение не удалось: SOCKS5 CONNECT rejected, code=5"),
            "ни один SOCKS-прокси не подключился: SOCKS5: сервер отклонил подключение от прокси (код 5)"
        );
        assert_eq!(
            humanize("кик в игровой фазе: multiplayer.disconnect.banned"),
            "кик в игровой фазе: бан на сервере"
        );
        assert_eq!(humanize("вход отклонён: Вы заблокированы"), "вход отклонён: Вы заблокированы");
        assert!(humanize("Не удалось подключиться к a:1: Connection refused (os error 111)")
            .ends_with("порт закрыт, сервер выключен или адрес неверный"));
    }
}
