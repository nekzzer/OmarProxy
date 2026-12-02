use super::theme::*;
use crate::protocol::{
    nbt::{self, Tag},
    packet, write_varint,
};
use bytes::BytesMut;

pub fn dialog(name: &str) -> BytesMut {
    let tag = compound(vec![
        ("type", s("minecraft:multi_action")),
        ("title", brand()),
        ("external_title", brand()),
        ("pause", Tag::Byte(0)),
        ("columns", Tag::Int(2)),
        (
            "body",
            Tag::List(
                10,
                vec![
                    line(join(vec![text("Привет, ", MUTED), text(name, TEXT)])),
                    line(text("Куда подключаемся? Порт по умолчанию 25565.", QUIET)),
                ],
            ),
        ),
        (
            "inputs",
            Tag::List(
                10,
                vec![
                    input("address", "Адрес сервера", "", 255),
                    input("nickname", "Ник", name, 16),
                ],
            ),
        ),
        (
            "actions",
            Tag::List(
                10,
                vec![
                    tip(
                        primary("Подключиться"),
                        "connect $(address) $(nickname)",
                        HALF,
                        "Зайти на сервер с этим ником",
                    ),
                    tip(label("Боты"), "bots list", HALF, "Кто онлайн и пул SOCKS"),
                    tip(label("Настройки"), "settings", HALF, "Ники, пароль, SOCKS"),
                    tip(label("Версия ботов"), "version", HALF, "Протокол для новых ботов"),
                    tip(label("Аккаунт"), "plan", HALF, "Тариф, срок и лимит"),
                    tip(label("Тарифы"), "plans", HALF, "Лимиты и цены"),
                    tip(text("Команды", MUTED), "help", HALF, "Список команд в чат"),
                ],
            ),
        ),
        (
            "exit_action",
            compound(vec![
                ("label", text("Закрыть", MUTED)),
                ("width", Tag::Int(HALF)),
            ]),
        ),
    ]);
    let mut out = packet(0x8a);
    write_varint(&mut out, 0);
    nbt::write(&mut out, &tag);
    out
}

pub fn handle(command: &str, name: &str) -> Option<BytesMut> {
    (command.trim() == "omar").then(|| dialog(name))
}
