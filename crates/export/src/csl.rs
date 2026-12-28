//! CSL-JSON, el formato de los programas que citan con estilos CSL:
//! <https://docs.citationstyles.org/en/stable/specification.html>.

use kento_core::{Contributor, ItemData, ItemType, PartialDate};
use serde_json::{Map, Value, json};

use crate::{Reference, cited, link, thesis};

pub(crate) fn document(references: &[Reference]) -> String {
    let items: Vec<Value> = references.iter().map(item).collect();
    format!("{:#}\n", Value::from(items))
}

fn item(Reference { key, item }: &Reference) -> Value {
    let data = &item.data;
    let is_thesis = data.item_type == ItemType::Thesis;
    let arxiv = data.arxiv_id.as_ref();
    let publisher = match data.item_type {
        ItemType::Thesis => data.institution.clone(),
        ItemType::Preprint => (data.publisher.clone()).or(arxiv.map(|_| "arXiv".to_owned())),
        ItemType::Report => (data.publisher.clone()).or_else(|| data.institution.clone()),
        _ => data.publisher.clone(),
    };
    // El número de un informe es suyo, no de una revista.
    let is_report = data.item_type == ItemType::Report;
    let (issue, report) = if is_report {
        (None, data.issue.clone())
    } else {
        (data.issue.clone(), None)
    };
    let number = arxiv.map(|id| format!("arXiv:{id}")).or(report);
    let fields = [
        ("id", key.as_str().into()),
        ("type", kind(data).into()),
        ("title", data.title.clone().into()),
        ("author", people(&data.authors)),
        ("issued", data.date.map(issued).into()),
        ("container-title", data.container_title.clone().into()),
        ("volume", data.volume.clone().into()),
        ("issue", issue.into()),
        ("page", data.pages.clone().into()),
        ("publisher", publisher.into()),
        ("genre", is_thesis.then(|| thesis::name(data)).into()),
        ("number", number.into()),
        ("DOI", data.doi.as_ref().map(ToString::to_string).into()),
        ("ISBN", data.isbn.as_ref().map(ToString::to_string).into()),
        ("ISSN", data.issn.as_ref().map(ToString::to_string).into()),
        ("URL", link(data).into()),
        ("language", data.language.clone().into()),
        ("abstract", data.abstract_text.clone().into()),
    ];
    let known = fields.into_iter().filter(|(_, value)| !value.is_null());
    let item: Map<String, Value> = known
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    item.into()
}

fn kind(data: &ItemData) -> &'static str {
    match data.item_type {
        ItemType::Article => "article-journal",
        ItemType::Thesis => "thesis",
        ItemType::Preprint => "article",
        ItemType::ConferencePaper => "paper-conference",
        ItemType::Book => "book",
        ItemType::BookChapter => "chapter",
        ItemType::Report => "report",
        ItemType::Other => "document",
    }
}

fn people(people: &[Contributor]) -> Value {
    if people.is_empty() {
        return Value::Null;
    }
    let names = people.iter().map(|person| match cited(person).as_ref() {
        Contributor::Person {
            given: Some(given),
            family,
            ..
        } => json!({"family": family, "given": given}),
        whole => json!({"literal": whole.to_string()}),
    });
    names.collect()
}

fn issued(date: PartialDate) -> Value {
    let rest = [date.month(), date.day()]
        .into_iter()
        .flatten()
        .map(u16::from);
    let parts: Vec<u16> = [date.year()].into_iter().chain(rest).collect();
    json!({"date-parts": [parts]})
}
