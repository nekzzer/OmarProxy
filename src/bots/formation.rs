use crate::protocol::{nbt, packet, write_varint};
use anyhow::{bail, ensure, Result};
use bytes::BytesMut;

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Circle,
    Line,
    Square,
}
impl Shape {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "circle" | "круг" => Some(Self::Circle),
            "line" | "линия" => Some(Self::Line),
            "square" | "квадрат" => Some(Self::Square),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Circle => "Круг",
            Self::Line => "Линия",
            Self::Square => "Квадрат",
        }
    }
}
pub fn points(shape: Shape, count: usize, spacing: f64) -> Result<Vec<[f64; 2]>> {
    ensure!(count > 0, "Нет ботов онлайн.");
    validate_spacing(spacing)?;
    let points: Vec<_> = (0..count)
        .map(|i| {
            let n = count as f64;
            let i = i as f64;
            match shape {
                Shape::Circle => {
                    let angle = std::f64::consts::TAU * i / n;
                    let radius = (n * spacing / std::f64::consts::TAU).max(3.0);
                    [radius * angle.cos(), radius * angle.sin()]
                }
                Shape::Line => [(i - (n - 1.0) / 2.0) * spacing, 3.0],
                Shape::Square => {
                    let side = (n * spacing / 4.0).max(4.0);
                    let at = 4.0 * i / n;
                    let step = at.fract() * side;
                    let half = side / 2.0;
                    match at.floor() as u8 {
                        0 => [-half + step, -half],
                        1 => [half, -half + step],
                        2 => [half - step, half],
                        _ => [-half, half - step],
                    }
                }
            }
        })
        .collect();
    bounded(points)
}

fn validate_spacing(spacing: f64) -> Result<()> {
    ensure!(
        spacing.is_finite() && (1.0..=8.0).contains(&spacing),
        "Интервал: от 1 до 8 блоков."
    );
    Ok(())
}

fn bounded(points: Vec<[f64; 2]>) -> Result<Vec<[f64; 2]>> {
    if points.iter().any(|p| p[0].hypot(p[1]) > 128.0) {
        bail!("Фигура больше 128 блоков. Уменьши интервал или число ботов.");
    }
    Ok(points)
}

fn glyph(c: char) -> Option<[u8; 7]> {
    Some(match c {
        'A' | 'А' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' | 'В' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' | 'С' => [
            0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' | 'Е' | 'Ё' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
        ],
        'H' | 'Н' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
        ],
        'J' => [
            0b00001, 0b00001, 0b00001, 0b00001, 0b10001, 0b10001, 0b01110,
        ],
        'K' | 'К' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' | 'М' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' | 'О' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' | 'Р' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' | 'Т' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
        ],
        'X' | 'Х' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110,
        ],
        '6' => [
            0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
        ],
        'Б' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'Г' => [
            0b11111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000,
        ],
        'Д' => [
            0b00110, 0b01010, 0b01010, 0b01010, 0b01010, 0b10001, 0b11111,
        ],
        'Ж' => [
            0b10001, 0b10001, 0b10101, 0b01110, 0b10101, 0b10001, 0b10001,
        ],
        'З' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110,
        ],
        'И' | 'Й' => [
            0b10001, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b10001,
        ],
        'Л' => [
            0b00110, 0b01010, 0b01010, 0b01010, 0b01010, 0b10001, 0b10001,
        ],
        'П' => [
            0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001,
        ],
        'У' => [
            0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b11100,
        ],
        'Ф' => [
            0b00100, 0b01110, 0b10101, 0b10101, 0b01110, 0b00100, 0b00100,
        ],
        'Ц' => [
            0b10010, 0b10010, 0b10010, 0b10010, 0b10010, 0b11111, 0b00001,
        ],
        'Ч' => [
            0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b00001,
        ],
        'Ш' => [
            0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111,
        ],
        'Щ' => [
            0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111, 0b00001,
        ],
        'Ъ' => [
            0b11000, 0b01000, 0b01000, 0b01110, 0b01001, 0b01001, 0b01110,
        ],
        'Ы' => [
            0b10001, 0b10001, 0b10001, 0b11101, 0b10101, 0b10101, 0b11101,
        ],
        'Ь' => [
            0b10000, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'Э' => [
            0b01110, 0b10001, 0b00001, 0b00111, 0b00001, 0b10001, 0b01110,
        ],
        'Ю' => [
            0b10010, 0b10101, 0b10101, 0b11101, 0b10101, 0b10101, 0b10010,
        ],
        'Я' => [
            0b01111, 0b10001, 0b10001, 0b01111, 0b00101, 0b01001, 0b10001,
        ],
        ' ' => [0; 7],
        '.' => [0, 0, 0, 0, 0, 0, 0b00100],
        ',' => [0, 0, 0, 0, 0, 0b00100, 0b01000],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        '?' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100],
        ':' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        '_' => [0, 0, 0, 0, 0, 0, 0b11111],
        _ => return None,
    })
}

pub fn text_points(text: &str, spacing: f64) -> Result<Vec<[f64; 2]>> {
    validate_spacing(spacing)?;
    ensure!(!text.trim().is_empty(), "Укажи текст с видимыми символами.");
    let chars: Vec<char> = text.chars().flat_map(char::to_uppercase).collect();
    ensure!(chars.len() <= 32, "Текст: максимум 32 символа.");
    let width = chars.len() * 6 - 1;
    let mut points = Vec::new();
    for (index, c) in chars.into_iter().enumerate() {
        let rows =
            glyph(c).ok_or_else(|| anyhow::anyhow!("Нет пиксельного шрифта для символа '{c}'."))?;
        for (row, bits) in rows.into_iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    let x = (index * 6 + col) as f64 - (width - 1) as f64 / 2.0;
                    points.push([x * spacing, (3 - row as i32) as f64 * spacing]);
                }
            }
        }
    }
    ensure!(!points.is_empty(), "Укажи текст с видимыми символами.");
    bounded(points)
}
pub fn is_menu(command: &str) -> bool {
    let mut args = command.split_whitespace();
    matches!(args.next(), Some("bots" | ".bots" | "/bots"))
        && args.next() == Some("figure")
        && args.next().is_none()
}
pub fn dialog() -> BytesMut {
    use crate::ui::theme::*;
    let tag = compound(vec![
        ("type", s("minecraft:multi_action")),
        ("title", title("Фигуры")),
        ("external_title", title("Фигуры ботов")),
        ("pause", nbt::Tag::Byte(0)),
        ("columns", nbt::Tag::Int(2)),
        (
            "body",
            nbt::Tag::List(
                10,
                vec![
                    line(text("Боты встанут вокруг тебя.", TEXT)),
                    line(text("Ровная площадка даст ровную фигуру.", QUIET)),
                ],
            ),
        ),
        (
            "inputs",
            nbt::Tag::List(
                10,
                vec![
                    input("text", "Текст для надписи", "OMAR", 32),
                    input("spacing", "Шаг между ботами, блоков", "1.5", 4),
                ],
            ),
        ),
        (
            "actions",
            nbt::Tag::List(
                10,
                vec![
                    tip(label("Круг"), "bots figure circle $(spacing)", HALF, "Кольцо вокруг тебя"),
                    tip(label("Линия"), "bots figure line $(spacing)", HALF, "Шеренга перед тобой"),
                    tip(label("Квадрат"), "bots figure square $(spacing)", HALF, "Квадрат вокруг тебя"),
                    tip(
                        primary("Надпись"),
                        "bots figure text $(text) $(spacing)",
                        HALF,
                        "Выложить текст из поля",
                    ),
                    tip(danger("Распустить"), "bots figure off", HALF, "Остановить фигуру"),
                ],
            ),
        ),
        ("exit_action", back()),
    ]);
    let mut frame = packet(0x8a);
    write_varint(&mut frame, 0);
    nbt::write(&mut frame, &tag);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn geometry_is_spaced_centered_bounded_and_finite() {
        let circle = points(Shape::Circle, 300, 1.5).unwrap();
        let radius = 300.0 * 1.5 / std::f64::consts::TAU;
        assert!(circle
            .iter()
            .all(|p| (p[0].hypot(p[1]) - radius).abs() < 1e-9));
        let line = points(Shape::Line, 5, 2.0).unwrap();
        assert_eq!(line[0], [-4.0, 3.0]);
        assert_eq!(line[4], [4.0, 3.0]);
        assert_eq!(
            points(Shape::Square, 4, 2.0).unwrap(),
            vec![[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0]]
        );
        assert!(points(Shape::Line, 1000, 2.0).is_err());
        for s in [f64::NAN, f64::INFINITY, 0.0, -1.0, 9.0] {
            assert!(points(Shape::Circle, 2, s).is_err());
        }
        assert!(points(Shape::Circle, 0, 1.5).is_err());
    }
    #[test]
    fn text_is_centered_uppercase_and_bounded() {
        let a = text_points("a", 1.0).unwrap();
        assert_eq!(a.len(), 18);
        assert_eq!(a.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min), -2.0);
        assert_eq!(
            a.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max),
            2.0
        );
        assert_eq!(a.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min), -3.0);
        assert_eq!(
            a.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max),
            3.0
        );
        assert_eq!(text_points("А", 1.0).unwrap(), a);
        assert!(text_points(" ", 1.0).is_err());
        assert!(text_points("😀", 1.0).is_err());
        assert!(text_points(&"A".repeat(33), 1.0).is_err());
        assert!(text_points("OMAROMAR", 8.0).is_err());
    }
    #[test]
    fn dialog_is_complete_and_menu_commands_are_exact() {
        let frame = dialog();
        let mut r = std::io::Cursor::new(frame.as_ref());
        assert_eq!(crate::protocol::read_varint(&mut r).unwrap(), 0x8a);
        assert_eq!(crate::protocol::read_varint(&mut r).unwrap(), 0);
        assert!(nbt::read(&mut r).unwrap().is_some());
        assert_eq!(r.position() as usize, frame.len());
        for prefix in ["bots", "/bots", ".bots"] {
            assert!(is_menu(&format!("{prefix} figure")));
        }
        assert!(!is_menu("bots figure circle"));
        assert!(!is_menu("figure"));
    }
}
