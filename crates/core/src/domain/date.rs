use std::fmt;

type Parts = (u16, Option<u8>, Option<u8>);

/// Fecha de publicación con la precisión que se conozca: año, mes o día.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(into = "Parts", try_from = "Parts")]
pub struct PartialDate {
    year: u16,
    month: Option<u8>,
    day: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("fecha no válida: año {year}, mes {month:?}, día {day:?}")]
pub struct InvalidDate {
    year: u16,
    month: Option<u8>,
    day: Option<u8>,
}

impl PartialDate {
    pub fn new(year: u16, month: Option<u8>, day: Option<u8>) -> Result<Self, InvalidDate> {
        let valid = (1000..=9999).contains(&year)
            && month.is_none_or(|month| (1..=12).contains(&month))
            && day.is_none_or(|day| month.is_some() && (1..=31).contains(&day));
        if valid {
            Ok(Self { year, month, day })
        } else {
            Err(InvalidDate { year, month, day })
        }
    }

    /// Para lo leído de la base, cuyos CHECK aplican las reglas de `new`.
    pub(crate) const fn from_checked(year: u16, month: Option<u8>, day: Option<u8>) -> Self {
        Self { year, month, day }
    }

    pub const fn year(self) -> u16 {
        self.year
    }

    pub const fn month(self) -> Option<u8> {
        self.month
    }

    pub const fn day(self) -> Option<u8> {
        self.day
    }
}

/// `2021-11-30`, `2021-11` o `2021`.
impl fmt::Display for PartialDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}", self.year)?;
        for part in [self.month, self.day].into_iter().flatten() {
            write!(f, "-{part:02}")?;
        }
        Ok(())
    }
}

impl From<PartialDate> for Parts {
    fn from(date: PartialDate) -> Self {
        (date.year, date.month, date.day)
    }
}

impl TryFrom<Parts> for PartialDate {
    type Error = InvalidDate;

    fn try_from((year, month, day): Parts) -> Result<Self, Self::Error> {
        Self::new(year, month, day)
    }
}

#[cfg(test)]
mod tests {
    use super::PartialDate;

    #[test]
    fn precision_goes_from_year_to_day() {
        for (year, month, day) in [
            (1605, None, None),
            (2020, Some(12), None),
            (2020, Some(1), Some(31)),
        ] {
            assert!(PartialDate::new(year, month, day).is_ok());
        }
        for (year, month, day) in [
            (20, None, None),
            (10_000, None, None),
            (2020, Some(0), None),
            (2020, Some(13), None),
            (2020, None, Some(1)),
            (2020, Some(5), Some(0)),
            (2020, Some(5), Some(32)),
        ] {
            assert!(
                PartialDate::new(year, month, day).is_err(),
                "{year} {month:?} {day:?}"
            );
        }
    }
}
