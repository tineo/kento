use std::fmt;

use super::text_enum;

text_enum!(
    /// Papel de un [`Contributor`] en la tabla `authors`.
    Role {
        Author = "author",
        Advisor = "advisor",
    }
);

/// Autor o asesor, tal como firma en una obra.
///
/// Se construye con [`person`](Self::person) o [`literal`](Self::literal), que
/// rechazan los nombres en blanco.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(into = "Parts", try_from = "Parts")]
pub enum Contributor {
    #[non_exhaustive]
    Person {
        given: Option<String>,
        family: String,
    },
    /// Una institución, o una persona cuyo nombre aún no se separó del apellido.
    #[non_exhaustive]
    Literal { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("el nombre está en blanco")]
pub struct BlankName;

impl Contributor {
    pub fn person(given: Option<&str>, family: &str) -> Result<Self, BlankName> {
        Ok(Self::Person {
            given: given.and_then(|given| non_blank(given).ok()),
            family: non_blank(family)?,
        })
    }

    pub fn literal(name: &str) -> Result<Self, BlankName> {
        Ok(Self::Literal {
            name: non_blank(name)?,
        })
    }

    /// «Pérez Ruiz, Ana», para que se vea si el nombre está separado.
    pub fn surname_first(&self) -> String {
        match self {
            Self::Person {
                given: Some(given),
                family,
            } => format!("{family}, {given}"),
            person => person.to_string(),
        }
    }

    /// Las formas de separar un nombre que llegó entero, para que alguien elija. No
    /// corta tras una partícula («Luis | de la Cruz») ni antes de una inicial
    /// («Jane Q. | Doe»).
    pub fn possible_splits(&self) -> Vec<Self> {
        let Self::Literal { name } = self else {
            return Vec::new();
        };
        let words: Vec<&str> = name.split_whitespace().collect();
        (1..words.len())
            .filter(|&cut| {
                !words[cut - 1].starts_with(char::is_lowercase) && !words[cut].ends_with('.')
            })
            .map(|cut| Self::Person {
                given: Some(words[..cut].join(" ")),
                family: words[cut..].join(" "),
            })
            .collect()
    }
}

/// Un nombre en JSON, con las mismas claves que usa CSL.
#[derive(serde::Serialize, serde::Deserialize)]
struct Parts {
    #[serde(skip_serializing_if = "Option::is_none")]
    given: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    literal: Option<String>,
}

impl From<Contributor> for Parts {
    fn from(contributor: Contributor) -> Self {
        let (given, family, literal) = match contributor {
            Contributor::Person { given, family } => (given, Some(family), None),
            Contributor::Literal { name } => (None, None, Some(name)),
        };
        Self {
            given,
            family,
            literal,
        }
    }
}

impl TryFrom<Parts> for Contributor {
    type Error = BlankName;

    fn try_from(parts: Parts) -> Result<Self, Self::Error> {
        match parts.family {
            Some(family) => Self::person(parts.given.as_deref(), &family),
            None => Self::literal(&parts.literal.unwrap_or_default()),
        }
    }
}

fn non_blank(name: &str) -> Result<String, BlankName> {
    match name.trim() {
        "" => Err(BlankName),
        name => Ok(name.to_owned()),
    }
}

/// El nombre como se lee: «Ana Pérez Ruiz».
impl fmt::Display for Contributor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Person {
                given: Some(given),
                family,
            } => write!(f, "{given} {family}"),
            Self::Person {
                given: None,
                family: name,
            }
            | Self::Literal { name } => f.write_str(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BlankName, Contributor};

    #[test]
    fn names_are_trimmed_and_never_blank() -> Result<(), BlankName> {
        let ana = Contributor::person(Some(" Ana "), " Pérez Ruiz ")?;
        assert_eq!(ana.to_string(), "Ana Pérez Ruiz");
        assert_eq!(
            Contributor::person(Some("  "), "Pérez")?,
            Contributor::person(None, "Pérez")?
        );
        assert_eq!(Contributor::literal(" OMS ")?.to_string(), "OMS");

        assert_eq!(Contributor::person(Some("Ana"), " "), Err(BlankName));
        assert_eq!(Contributor::literal(""), Err(BlankName));
        Ok(())
    }

    #[test]
    fn a_whole_name_can_be_split_in_several_ways() -> Result<(), BlankName> {
        let splits = |name| -> Result<Vec<Contributor>, BlankName> {
            Ok(Contributor::literal(name)?.possible_splits())
        };
        let person = |given, family| Contributor::person(Some(given), family);
        assert_eq!(
            splits("José Luis Quispe Mamani")?,
            [
                person("José", "Luis Quispe Mamani")?,
                person("José Luis", "Quispe Mamani")?,
                person("José Luis Quispe", "Mamani")?,
            ]
        );
        assert_eq!(splits("Luis de la Cruz")?, [person("Luis", "de la Cruz")?]);
        assert_eq!(splits("Jane Q. Doe")?, [person("Jane Q.", "Doe")?]);
        assert_eq!(splits("OMS")?, []);
        assert_eq!(person("Ana", "Paz Soto")?.possible_splits(), []);
        Ok(())
    }
}
