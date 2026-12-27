use seam_core::{Direction, KeyCombination, MouseButton, Position, RealAct};
use seam_screen::{ScreenError, position_on_the_desktop};
use thiserror::Error;

const LONGEST_TEXT: usize = 20_000;
const CHARACTERS_AT_ONCE: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unit {
    PointTo { left: i32, top: i32 },
    Click(MouseButton),
    Scroll(Direction, u8),
    Press(KeyCombination),
    Write(String),
}

#[derive(Debug, Error)]
pub enum PlanError {
    #[error(transparent)]
    Screen(#[from] ScreenError),
    #[error("the text is longer than {LONGEST_TEXT} characters")]
    TooLong,
    #[error("the text has a character that cannot be typed: {0:?}")]
    NotTypeable(char),
}

pub fn units_of(act: RealAct) -> Result<Vec<Unit>, PlanError> {
    Ok(match act {
        RealAct::Click {
            at,
            button,
            is_double,
        } => {
            let clicks = if is_double { 2 } else { 1 };
            let mut units = vec![point_to(at)?];
            units.extend(std::iter::repeat_n(Unit::Click(button), clicks));
            units
        }
        RealAct::Scroll {
            at,
            direction,
            amount,
        } => {
            let mut units = vec![point_to(at)?];
            units.extend(std::iter::repeat_n(
                Unit::Scroll(direction, 1),
                amount.into(),
            ));
            units
        }
        RealAct::Press { keys } => vec![Unit::Press(keys)],
        RealAct::Type { text } => write(&text)?,
    })
}

fn point_to(position: Position) -> Result<Unit, ScreenError> {
    let (left, top) = position_on_the_desktop(position)?;
    Ok(Unit::PointTo { left, top })
}

fn write(text: &str) -> Result<Vec<Unit>, PlanError> {
    let text: Vec<char> = text.replace("\r\n", "\n").chars().collect();
    if text.len() > LONGEST_TEXT {
        return Err(PlanError::TooLong);
    }
    let is_typeable = |c: &char| !c.is_control() || ['\n', '\t'].contains(c);
    if let Some(odd) = text.iter().find(|c| !is_typeable(c)) {
        return Err(PlanError::NotTypeable(*odd));
    }
    let units = text.chunks(CHARACTERS_AT_ONCE);
    Ok(units
        .map(|unit| Unit::Write(unit.iter().collect()))
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Result<Vec<Unit>, PlanError> {
        units_of(RealAct::Type {
            text: text.to_owned(),
        })
    }

    #[test]
    fn a_text_is_typed_in_short_units_that_together_are_the_text() {
        let units = typed("Räksmörgås 🦐\r\nand more").unwrap();

        let whole: String = units
            .iter()
            .map(|unit| match unit {
                Unit::Write(part) => {
                    assert!(part.chars().count() <= CHARACTERS_AT_ONCE);
                    part.as_str()
                }
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(whole, "Räksmörgås 🦐\nand more");
    }

    #[test]
    fn what_cannot_be_typed_is_refused_before_anything_is_sent() {
        assert!(matches!(
            typed("a\u{1b}[31m"),
            Err(PlanError::NotTypeable('\u{1b}'))
        ));
        assert!(matches!(
            typed(&"a".repeat(20_001)),
            Err(PlanError::TooLong)
        ));
    }
}
