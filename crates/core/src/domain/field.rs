use std::fmt::Display;

use super::{
    ArxivId, Contributor, Doi, Handle, Isbn, Issn, ItemData, ItemType, PartialDate, text_enum,
};

text_enum!(
    /// Un dato de [`ItemData`], para poder revisarlos de uno en uno.
    Field {
        ItemType = "item_type",
        Title = "title",
        Authors = "authors",
        Advisors = "advisors",
        Date = "date",
        Abstract = "abstract",
        Language = "language",
        ContainerTitle = "container_title",
        Volume = "volume",
        Issue = "issue",
        Pages = "pages",
        Publisher = "publisher",
        Institution = "institution",
        Faculty = "faculty",
        Degree = "degree",
        RepositoryUrl = "repository_url",
        Doi = "doi",
        ArxivId = "arxiv_id",
        Handle = "handle",
        Isbn = "isbn",
        Issn = "issn",
    }
);

impl Field {
    /// Cómo se llama para quien usa la aplicación.
    pub const fn label(self) -> &'static str {
        match self {
            Self::ItemType => "tipo",
            Self::Title => "título",
            Self::Authors => "autores",
            Self::Advisors => "asesores",
            Self::Date => "fecha",
            Self::Abstract => "resumen",
            Self::Language => "idioma",
            Self::ContainerTitle => "revista",
            Self::Volume => "volumen",
            Self::Issue => "número",
            Self::Pages => "páginas",
            Self::Publisher => "editorial",
            Self::Institution => "institución",
            Self::Faculty => "facultad",
            Self::Degree => "grado",
            Self::RepositoryUrl => "repositorio",
            Self::Doi => "DOI",
            Self::ArxivId => "arXiv",
            Self::Handle => "handle",
            Self::Isbn => "ISBN",
            Self::Issn => "ISSN",
        }
    }
}

/// Aplica una macro al atributo de [`ItemData`] que corresponde a cada [`Field`].
macro_rules! with_attribute {
    ($field:expr, $apply:ident) => {
        match $field {
            Field::ItemType => $apply!(item_type),
            Field::Title => $apply!(title),
            Field::Authors => $apply!(authors),
            Field::Advisors => $apply!(advisors),
            Field::Date => $apply!(date),
            Field::Abstract => $apply!(abstract_text),
            Field::Language => $apply!(language),
            Field::ContainerTitle => $apply!(container_title),
            Field::Volume => $apply!(volume),
            Field::Issue => $apply!(issue),
            Field::Pages => $apply!(pages),
            Field::Publisher => $apply!(publisher),
            Field::Institution => $apply!(institution),
            Field::Faculty => $apply!(faculty),
            Field::Degree => $apply!(degree),
            Field::RepositoryUrl => $apply!(repository_url),
            Field::Doi => $apply!(doi),
            Field::ArxivId => $apply!(arxiv_id),
            Field::Handle => $apply!(handle),
            Field::Isbn => $apply!(isbn),
            Field::Issn => $apply!(issn),
        }
    };
}

impl ItemData {
    /// El valor de un campo, como texto para mostrar. `None` si falta.
    pub fn value(&self, field: Field) -> Option<String> {
        macro_rules! value {
            ($attribute:ident) => {
                self.$attribute.shown()
            };
        }
        with_attribute!(field, value)
    }

    /// Escribe el valor de un campo, en la misma forma en que lo da [`value`](Self::value).
    /// Un texto en blanco lo borra. Los identificadores valen también como URL.
    pub fn set_value(&mut self, field: Field, text: &str) -> Result<(), InvalidValue> {
        macro_rules! write {
            ($attribute:ident) => {
                self.$attribute.write(text.trim())
            };
        }
        let is_link = |text: &str| text.starts_with("https://") || text.starts_with("http://");
        if field == Field::RepositoryUrl && !text.trim().is_empty() && !is_link(text.trim()) {
            return Err(InvalidValue::new(
                text,
                "una dirección empieza por https://",
            ));
        }
        with_attribute!(field, write).map_err(|expected| InvalidValue::new(text, expected))
    }

    /// Toma de `other` el valor de un campo, tenga lo que tenga.
    pub fn copy_field(&mut self, field: Field, other: &Self) {
        macro_rules! copy {
            ($attribute:ident) => {
                self.$attribute.clone_from(&other.$attribute)
            };
        }
        with_attribute!(field, copy);
    }

    /// Toma de `other` los campos que aquí faltan. No mezcla listas de personas: o vale
    /// la propia o la ajena entera.
    pub fn fill_gaps(&mut self, other: &Self) {
        for &field in Field::ALL {
            if self.value(field).is_none() {
                self.copy_field(field, other);
            }
        }
    }

    /// Lo que falta para poder citar la obra, según su tipo.
    pub fn missing(&self) -> Vec<Field> {
        let needed: &[Field] = match self.item_type {
            ItemType::Article | ItemType::ConferencePaper | ItemType::BookChapter => &[
                Field::Title,
                Field::Authors,
                Field::Date,
                Field::ContainerTitle,
            ],
            ItemType::Thesis => &[
                Field::Title,
                Field::Authors,
                Field::Date,
                Field::Institution,
                Field::Degree,
            ],
            ItemType::Book | ItemType::Report => {
                &[Field::Title, Field::Authors, Field::Date, Field::Publisher]
            }
            ItemType::Preprint | ItemType::Other => &[Field::Title, Field::Authors, Field::Date],
        };
        needed
            .iter()
            .copied()
            .filter(|field| self.value(*field).is_none())
            .collect()
    }
}

/// Lo que se escribió no vale para ese campo. El mensaje dice qué se esperaba.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("«{text}» no vale: {expected}")]
pub struct InvalidValue {
    text: String,
    expected: &'static str,
}

impl InvalidValue {
    fn new(text: &str, expected: &'static str) -> Self {
        Self {
            text: text.trim().to_owned(),
            expected,
        }
    }
}

/// Cómo se escribe el valor de un campo. El error dice qué se esperaba.
trait Written {
    fn write(&mut self, text: &str) -> Result<(), &'static str>;
}

/// Lo que se puede dejar vacío y, si no, hay que saber leer.
macro_rules! written {
    ($($type:ty: $read:expr, $expected:literal;)+) => {$(
        impl Written for Option<$type> {
            fn write(&mut self, text: &str) -> Result<(), &'static str> {
                let read: fn(&str) -> Option<$type> = $read;
                *self = match text {
                    "" => None,
                    text => Some(read(text).ok_or($expected)?),
                };
                Ok(())
            }
        }
    )+};
}

written! {
    String: |text| Some(text.to_owned()), "un texto";
    PartialDate: read_date, "una fecha es como 2021, 2021-05 o 2021-05-30";
    Doi: |text| Doi::parse(text).ok(), "un DOI es como 10.1234/abcd";
    ArxivId: |text| ArxivId::parse(text).ok(), "un número de arXiv es como 1706.03762";
    Handle: |text| Handle::parse(text).ok(), "un handle es como 20.500.12672/17777";
    Isbn: |text| Isbn::parse(text).ok(), "un ISBN tiene 10 o 13 cifras, y alguna no cuadra";
    Issn: |text| Issn::parse(text).ok(), "un ISSN tiene 8 cifras, y alguna no cuadra";
}

/// Con el año delante, o detrás como se escribe a mano: `30/05/2021`.
fn read_date(text: &str) -> Option<PartialDate> {
    let mut parts: Vec<&str> = text.split(['-', '/']).map(str::trim).collect();
    if parts.last().is_some_and(|last| last.len() == 4) {
        parts.reverse();
    }
    let small = |part: Option<&&str>| part.map(|part| part.parse::<u8>()).transpose().ok();
    match parts.as_slice() {
        [year, rest @ ..] if year.len() == 4 && rest.len() <= 2 => PartialDate::new(
            year.parse().ok()?,
            small(rest.first())?,
            small(rest.get(1))?,
        )
        .ok(),
        _ => None,
    }
}

impl Written for ItemType {
    fn write(&mut self, text: &str) -> Result<(), &'static str> {
        *self = Self::parse(text).ok_or("no es un tipo de obra")?;
        Ok(())
    }
}

impl Written for Vec<Contributor> {
    /// «Apellido, Nombre», separados por punto y coma. Sin coma, el nombre se guarda entero.
    fn write(&mut self, text: &str) -> Result<(), &'static str> {
        let mut people = Self::new();
        for name in text
            .split([';', '\n'])
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            // Quien ya estaba se queda igual: «Condori» puede ser solo un apellido.
            let known = self.iter().find(|person| person.surname_first() == name);
            people.push(match (known, name.split_once(',')) {
                (Some(person), _) => person.clone(),
                (None, Some((family, given))) => Contributor::person(Some(given), family)
                    .map_err(|_| "delante de la coma va el apellido")?,
                (None, None) => {
                    Contributor::literal(name).map_err(|_| "falta el nombre de alguien")?
                }
            });
        }
        *self = people;
        Ok(())
    }
}

/// Cómo se muestra el valor de un campo.
trait Shown {
    fn shown(&self) -> Option<String>;
}

impl<T: Display> Shown for Option<T> {
    fn shown(&self) -> Option<String> {
        self.as_ref().map(ToString::to_string)
    }
}

impl Shown for ItemType {
    fn shown(&self) -> Option<String> {
        Some(self.as_str().to_owned())
    }
}

impl Shown for Vec<Contributor> {
    fn shown(&self) -> Option<String> {
        let names: Vec<String> = self.iter().map(Contributor::surname_first).collect();
        (!names.is_empty()).then(|| names.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::{Contributor, Field, ItemData, ItemType};
    use crate::domain::PartialDate;

    #[test]
    fn values_are_shown_as_a_person_would_write_them() -> Result<(), Box<dyn Error>> {
        let data = ItemData {
            date: Some(PartialDate::new(2021, Some(5), None)?),
            authors: vec![
                Contributor::person(Some("José"), "Quispe Mamani")?,
                Contributor::person(None, "Condori")?,
                Contributor::literal("Ana Paz Soto")?,
            ],
            ..ItemData::new(ItemType::Thesis)
        };
        assert_eq!(data.value(Field::Date).as_deref(), Some("2021-05"));
        assert_eq!(
            data.value(Field::Authors).as_deref(),
            Some("Quispe Mamani, José; Condori; Ana Paz Soto")
        );
        assert_eq!(data.value(Field::ItemType).as_deref(), Some("thesis"));
        assert_eq!(data.value(Field::Advisors), None);
        Ok(())
    }

    /// Lo que se muestra se puede volver a escribir tal cual, y sale lo mismo.
    #[test]
    fn writing_a_value_is_the_opposite_of_showing_it() -> Result<(), Box<dyn Error>> {
        let mut data = ItemData::new(ItemType::Article);
        for (field, text) in [
            (Field::ItemType, "thesis"),
            (Field::Title, "Minería en Puno"),
            (Field::Authors, "Quispe Mamani, José; Paz, Ana; OMS"),
            (Field::Advisors, "Núñez, Rosa"),
            (Field::Date, "2021-05-30"),
            (Field::Abstract, "Un resumen."),
            (Field::Language, "es"),
            (Field::ContainerTitle, "Revista"),
            (Field::Volume, "7"),
            (Field::Issue, "2"),
            (Field::Pages, "1-9"),
            (Field::Publisher, "Editorial"),
            (Field::Institution, "UNMSM"),
            (Field::Faculty, "FISI"),
            (Field::Degree, "Ingeniero"),
            (Field::RepositoryUrl, "https://repositorio.pe/1"),
            (Field::Doi, "10.1234/abc"),
            (Field::ArxivId, "1706.03762"),
            (Field::Handle, "20.500.12672/17777"),
            (Field::Isbn, "9780306406157"),
            (Field::Issn, "0378-5955"),
        ] {
            data.set_value(field, text)?;
            assert_eq!(data.value(field).as_deref(), Some(text), "{field:?}");
        }
        assert!(Field::ALL.iter().all(|&field| data.value(field).is_some()));

        for &field in Field::ALL.iter().filter(|&&field| field != Field::ItemType) {
            data.set_value(field, "  ")?;
        }
        assert_eq!(data, ItemData::new(ItemType::Thesis));
        Ok(())
    }

    #[test]
    fn values_can_be_written_as_people_do() -> Result<(), Box<dyn Error>> {
        let mut data = ItemData::new(ItemType::Article);
        for (field, text, expected) in [
            (Field::Date, "30/5/2021", "2021-05-30"),
            (Field::Date, " 05/2021 ", "2021-05"),
            (Field::Doi, "https://doi.org/10.1234/ABC", "10.1234/abc"),
            (Field::ArxivId, "arXiv:1706.03762v5", "1706.03762"),
            (Field::Isbn, "0-306-40615-2", "9780306406157"),
            (
                Field::Authors,
                "Paz , Ana ;; \n Quispe,José;",
                "Paz, Ana; Quispe, José",
            ),
        ] {
            data.set_value(field, text)?;
            assert_eq!(data.value(field).as_deref(), Some(expected), "{text}");
        }
        // Tocar la lista no cambia a quien ya estaba.
        let condori = Contributor::person(None, "Condori")?;
        data.authors = vec![condori.clone()];
        data.set_value(Field::Authors, "Condori; Paz, Ana")?;
        assert_eq!(
            data.authors,
            [condori, Contributor::person(Some("Ana"), "Paz")?]
        );
        Ok(())
    }

    #[test]
    fn a_wrong_value_changes_nothing_and_says_what_was_expected() -> Result<(), Box<dyn Error>> {
        let mut data = ItemData {
            doi: Some(crate::domain::Doi::parse("10.1/x")?),
            ..ItemData::new(ItemType::Article)
        };
        let before = data.clone();
        for (field, text) in [
            (Field::ItemType, "tesis"),
            (Field::ItemType, ""),
            (Field::Date, "ayer"),
            (Field::Date, "2021-13"),
            (Field::Date, "21"),
            (Field::Date, "2021-05-30-1"),
            (Field::Date, "2021-"),
            (Field::Doi, "abc"),
            (Field::ArxivId, "abc"),
            (Field::Handle, "abc"),
            (Field::Isbn, "9780306406158"),
            (Field::Issn, "0378-5956"),
            (Field::RepositoryUrl, "javascript:alert(1)"),
            (Field::Authors, "Paz, Ana; , José"),
        ] {
            assert!(data.set_value(field, text).is_err(), "{field:?} {text}");
            assert_eq!(data, before, "{field:?} {text}");
        }
        let error = data
            .set_value(Field::Date, " ayer ")
            .map_err(|e| e.to_string());
        let expected = "«ayer» no vale: una fecha es como 2021, 2021-05 o 2021-05-30";
        assert_eq!(error, Err(expected.to_owned()));
        Ok(())
    }

    #[test]
    fn what_is_missing_depends_on_the_kind_of_work() {
        let missing = |item_type| ItemData::new(item_type).missing();
        assert_eq!(
            missing(ItemType::Thesis),
            [
                Field::Title,
                Field::Authors,
                Field::Date,
                Field::Institution,
                Field::Degree
            ]
        );
        assert!(missing(ItemType::Article).contains(&Field::ContainerTitle));
        assert!(!missing(ItemType::Preprint).contains(&Field::ContainerTitle));

        let titled = ItemData {
            title: Some("x".into()),
            ..ItemData::new(ItemType::Preprint)
        };
        assert_eq!(titled.missing(), [Field::Authors, Field::Date]);
    }
}
