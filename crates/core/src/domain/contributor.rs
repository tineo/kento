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
#[derive(Debug, Clone, PartialEq, Eq)]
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
}
