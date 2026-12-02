use crate::player::PlayerManager;
use std::sync::Arc;
use tokio::sync::RwLock;

pub struct CommandHandler {
    player_manager: Arc<RwLock<PlayerManager>>,
}
impl CommandHandler {
    pub fn new(player_manager: Arc<RwLock<PlayerManager>>) -> Self {
        Self { player_manager }
    }
    pub async fn handle_command(&self, command: &str) -> Option<String> {
        match command.split_whitespace().next()? {
            "online" => Some(format!(
                "§7Онлайн: {}",
                self.player_manager.read().await.count()
            )),
            _ => None,
        }
    }
}

type Entry = (&'static str, &'static str);
type Page<'a> = (&'static str, &'a [Entry]);

const SIGN_IN: &[Entry] = &[
    ("help [страница]", "список команд"),
    ("login <пароль>", "войти"),
    ("register <пароль> <повтор>", "создать аккаунт"),
];

pub fn help(auth: &crate::accounts::Session, backend: bool, cmd: &str) -> bytes::BytesMut {
    let prefix = auth.command_prefix();
    if !auth.authenticated {
        return render_help(cmd, &prefix, &[("Вход", SIGN_IN)]);
    }
    let mut main = vec![
        ("help [страница]", "список команд"),
        ("omar", "открыть меню"),
        ("connect <адрес> [ник]", "войти на сервер"),
        ("lobby", "вернуться в лобби"),
        ("online", "игроки на прокси"),
        ("ping", "задержка до прокси"),
    ];
    if !backend {
        main.push(("spawn", "на спавн лобби"));
    }
    let launch = [
        ("bots list", "состояние ботов"),
        (
            if backend {
                "bots connect <число> <мс> [адрес]"
            } else {
                "bots connect <число> <мс> <адрес>"
            },
            "подключить",
        ),
        ("bots stop", "отключить всех своих ботов"),
        ("version [версия|auto]", "версия новых ботов"),
    ];
    let server_title = |title, lobby_title| if backend { title } else { lobby_title };
    let mut pages: Vec<Page> = vec![
        ("Основное", &main),
        (
            "Аккаунт",
            &[
                ("plan", "мой тариф и лимит"),
                ("plans", "тарифы и цены"),
                ("prefix [символ]", "префикс команд"),
            ],
        ),
        ("Мои боты", &launch),
        (
            "Настройки ботов",
            &[
                ("settings", "открыть настройки"),
                ("settings pattern <шаблон>", "шаблон ника"),
                ("settings auth <on|off>", "авторегистрация"),
                ("settings chat <on|off>", "чат ботов"),
                ("settings reconnect <on|off>", "повторный вход"),
                ("settings proxy <on|off>", "соединение через SOCKS"),
                ("settings proxy status", "состояние списка SOCKS"),
                ("settings proxy refresh", "обновить список SOCKS"),
            ],
        ),
        (
            server_title("Движение", "Движение на сервере"),
            &[
                ("bots follow [off]", "следовать за тобой"),
                ("bots spin [радиус]", "кружить рядом"),
                ("bots move <x> <y> <z>", "идти к точке"),
                ("bots randommove", "бродить рядом"),
            ],
        ),
        (
            server_title("Построения", "Построения на сервере"),
            &[
                ("bots figure", "выбрать фигуру"),
                ("bots figure circle [интервал]", "круг"),
                ("bots figure line [интервал]", "линия"),
                ("bots figure square [интервал]", "квадрат"),
                ("bots figure text <текст> [интервал]", "надпись"),
                ("bots figure off", "остановить построение"),
            ],
        ),
        (
            server_title("Действия", "Действия на сервере"),
            &[
                ("bots chat <текст или /команда>", "отправить"),
                ("bots attack <id>", "ударить сущность"),
                ("bots interact <id>", "нажать на сущность"),
                ("bots swing [main|offhand]", "взмахнуть рукой"),
                ("bots use [main|offhand]", "использовать предмет"),
                ("bots offhand", "поменять предметы в руках"),
                ("bots map [next|wall|off]", "карты ботов"),
            ],
        ),
        (
            server_title("Инвентарь", "Инвентарь на сервере"),
            &[
                ("bots invclick <слот> [кнопка] [режим]", "нажать"),
                ("bots hotbarclick <0-8>", "выбрать слот"),
                ("bots invmirror <on|off>", "повторять клики"),
                ("bots drop [all]", "выбросить предмет или стак"),
                ("bots dropall", "выбросить весь инвентарь"),
                ("bots windowclose", "закрыть окно"),
            ],
        ),
    ];
    if auth.is_admin() {
        pages.push((
            "Администратор",
            &[
                ("plan give <ник> <тариф> [дни]", "выдать тариф"),
                ("plan info <ник>", "аккаунт игрока"),
            ],
        ));
    }
    render_help(cmd, &prefix, &pages)
}

fn render_help(cmd: &str, prefix: &str, pages: &[Page]) -> bytes::BytesMut {
    use super::theme::*;
    let mut args = cmd.split_whitespace().skip(1);
    let page = args.next().map_or(Some(1), |n| n.parse::<usize>().ok());
    let Some(page) = page.filter(|n| (1..=pages.len()).contains(n) && args.next().is_none()) else {
        return super::packet_handler::chat_component(&join(vec![
            text(&format!("Страниц всего {}. ", pages.len()), MUTED),
            page_link(1, "Открыть первую", ACCENT),
        ]));
    };
    let (title, entries) = pages[page - 1];
    let mut lines = vec![
        text(" ", TEXT),
        join(vec![
            strong(title, TEXT),
            text(&format!("   {page} из {}", pages.len()), QUIET),
        ]),
    ];
    for &(usage, description) in entries {
        let split = usage.find(['<', '[']).unwrap_or(usage.len());
        let (literal, args) = usage.split_at(usage[..split].trim_end().len());
        let name = format!("{prefix}{literal}");
        let fill = if args.is_empty() {
            name.clone()
        } else {
            format!("{name} ")
        };
        lines.push(join(vec![
            text("  ", TEXT),
            suggest(vec![text(&name, ACCENT), text(args, QUIET)], &fill),
            text(&format!("  {description}"), MUTED),
        ]));
    }
    if pages.len() > 1 {
        let mut nav = vec![text("  ", TEXT)];
        if page > 1 {
            nav.push(page_link(page - 1, "‹", ACCENT));
        } else {
            nav.push(text("‹", QUIET));
        }
        for n in 1..=pages.len() {
            nav.push(text("  ", TEXT));
            nav.push(if n == page {
                strong(&n.to_string(), TEXT)
            } else {
                page_link(n, &n.to_string(), QUIET)
            });
        }
        nav.push(text("  ", TEXT));
        if page < pages.len() {
            nav.push(page_link(page + 1, "›", ACCENT));
        } else {
            nav.push(text("›", QUIET));
        }
        lines.push(join(nav));
    }
    super::packet_handler::chat_component(&lines_component(lines))
}

fn page_link(page: usize, caption: &str, color: &str) -> crate::protocol::nbt::Tag {
    use super::theme::*;
    compound(vec![
        ("text", s(caption)),
        ("color", s(color)),
        (
            "click_event",
            compound(vec![
                ("action", s("run_command")),
                ("command", s(&format!("/help {page}"))),
            ]),
        ),
        (
            "hover_event",
            compound(vec![
                ("action", s("show_text")),
                ("value", text(&format!("Страница {page}"), MUTED)),
            ]),
        ),
    ])
}

fn lines_component(lines: Vec<crate::protocol::nbt::Tag>) -> crate::protocol::nbt::Tag {
    use super::theme::{join, text, TEXT};
    let mut parts = Vec::with_capacity(lines.len() * 2);
    for line in lines {
        if !parts.is_empty() {
            parts.push(text("\n", TEXT));
        }
        parts.push(line);
    }
    join(parts)
}
