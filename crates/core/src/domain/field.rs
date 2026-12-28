use std::fmt::Display;

use super::{Contributor, ItemData, ItemType, text_enum};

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
    /// Con el apellido delante, para que se vea si el nombre está separado.
    fn shown(&self) -> Option<String> {
        let names = self.iter().map(|person| match person {
            Contributor::Person {
                given: Some(given),
                family,
            } => format!("{family}, {given}"),
            person => person.to_string(),
        });
        (!self.is_empty()).then(|| names.collect::<Vec<_>>().join("; "))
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
