//! Lo que dicen las primeras páginas de una tesis: universidad, facultad, grado,
//! autores y asesores.

use std::collections::HashMap;

use kento_core::Contributor;
use lazy_regex::{regex, regex_captures, regex_is_match};

use crate::{
    names::{calm, is_proper_name, parse_person},
    text::squash,
};

/// La carátula, el jurado y la ficha de datos que añaden algunos repositorios.
const PAGES: usize = 5;

/// Con más palabras que estas, la primera página ya no es una carátula.
const MAX_COVER_WORDS: usize = 250;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cover {
    pub institution: Option<String>,
    pub faculty: Option<String>,
    pub degree: Option<String>,
    pub authors: Vec<Contributor>,
    pub advisors: Vec<Contributor>,
    pub year: Option<u16>,
}

/// Lee la carátula, o nada si el documento no parece una tesis.
pub fn read(pages: &[String]) -> Option<Cover> {
    let pages = &pages[..pages.len().min(PAGES)];
    // La bibliografía de un artículo también dice «Tesis para optar el grado de...»,
    // pero su primera página está llena de texto.
    let front = pages.iter().find(|page| !page.trim().is_empty())?;
    if front.split_whitespace().count() > MAX_COVER_WORDS {
        return None;
    }
    let lines: Vec<&str> = pages
        .iter()
        .flat_map(|page| page.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let degree = degree(&lines).or_else(|| programme(front));
    if degree.is_none() && !lines.iter().any(|line| announces_a_thesis(line)) {
        return None;
    }
    let universities = universities(pages);
    let institution = institution(&lines).or_else(|| most_mentioned(&universities));
    Some(Cover {
        institution: institution.map(|name| whole_name(name, &universities)),
        faculty: faculty(&lines),
        degree,
        authors: people(&lines, Role::Author),
        advisors: people(&lines, Role::Advisor),
        year: pages.iter().find_map(|page| last_year(page)),
    })
}

impl Cover {
    /// Si una línea de la portada no puede ser parte del título.
    pub fn explains(&self, line: &str) -> bool {
        is_label(line) || self.names_someone(line)
    }

    fn names_someone(&self, line: &str) -> bool {
        let line = squash(line);
        self.authors.iter().chain(&self.advisors).any(|person| {
            person
                .to_string()
                .split_whitespace()
                .all(|word| line.contains(&squash(word)))
        })
    }

    /// Completa los autores con el que guarda el archivo, `embedded`.
    pub fn guess_author(&mut self, front: &str, title: Option<&str>, embedded: Option<&str>) {
        let embedded = embedded.and_then(parse_person);
        if self.authors.is_empty() {
            let author = self.unlabelled_author(front, title, embedded.as_ref());
            self.authors.extend(author);
        }
        for author in &mut self.authors {
            if let Some(split) = embedded
                .as_ref()
                .and_then(|other| split_by_order(author, other))
            {
                *author = split;
            }
        }
    }

    /// En algunas carátulas el autor va sin etiqueta. Vale el que trae el archivo, si
    /// se lee en la portada: a menudo es solo el usuario del ordenador. Si no, el único
    /// nombre de la portada que quede sin explicar y no sea parte del título.
    fn unlabelled_author(
        &self,
        front: &str,
        title: Option<&str>,
        embedded: Option<&Contributor>,
    ) -> Option<Contributor> {
        let page = squash(front);
        let embedded = embedded.filter(|author| {
            let name = author.to_string();
            name.split_whitespace()
                .all(|word| page.contains(&squash(word)))
        });
        if let Some(author) = embedded {
            // Mejor como lo escribe la portada, que puede llevar otro orden.
            let mut shown = front.lines().filter_map(parse_person);
            let shown = shown.find(|shown| {
                matches!(author, Contributor::Literal { .. })
                    && split_by_order(shown, author).is_some()
            });
            return Some(shown.unwrap_or_else(|| author.clone()));
        }
        let title = title.map(squash).unwrap_or_default();
        let lines: Vec<&str> = front
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let mut names = (0..lines.len())
            .filter(|&i| !self.explains(lines[i]) && !title.contains(&squash(lines[i])))
            .filter(|&i| !is_place(&lines[i..]))
            .filter_map(|i| parse_person(lines[i]));
        match (names.next(), names.next()) {
            (Some(name), None) => Some(name),
            _ => None,
        }
    }
}

/// Separa un nombre de la portada si el archivo lo guarda al revés: en «Tuomas Tiensuu» y
/// «Tiensuu Tuomas», lo que cambia de sitio es el apellido.
fn split_by_order(shown: &Contributor, stored: &Contributor) -> Option<Contributor> {
    let (Contributor::Literal { name: shown, .. }, Contributor::Literal { name: stored, .. }) =
        (shown, stored)
    else {
        return None;
    };
    let shown: Vec<&str> = shown.split_whitespace().collect();
    let key = |words: &[&str]| words.iter().map(|word| squash(word)).collect::<Vec<_>>();
    let stored = key(&stored.split_whitespace().collect::<Vec<_>>());
    let cut = (1..shown.len()).find(|&cut| {
        let (given, family) = shown.split_at(cut);
        key(&[family, given].concat()) == stored
    })?;
    let (given, family) = shown.split_at(cut);
    Contributor::person(Some(&given.join(" ")), &family.join(" ")).ok()
}

fn is_label(line: &str) -> bool {
    is_institution(line)
        || faculty_rank(line).is_some()
        || announces_a_thesis(line)
        || label(line).is_some()
        || degree_phrase(line).is_some()
        || is_programme(line)
        || regex_is_match!(
            r"(?i)\bdecana de am[ée]rica\b|^(?:programa|curso|carrera|departamento) de\b",
            line
        )
}

/// «São Paulo» parece el nombre de una persona, pero el año que lo sigue lo delata.
fn is_place(lines: &[&str]) -> bool {
    lines.get(1).is_some_and(|next| {
        regex_is_match!(
            r"(?i)^(?:\p{L}+,?\s+(?:de\s+|del\s+)?)?(?:19|20)\d\d$",
            next
        )
    })
}

fn announces_a_thesis(line: &str) -> bool {
    let line = squash(line);
    matches!(
        line.as_str(),
        "tesis"
            | "tese"
            | "thesis"
            | "dissertation"
            | "dissertacao"
            | "tesina"
            | "monografia"
            | "tesisdoctoral"
            | "tesisprofesional"
            | "tesisdegrado"
            | "tesisdemaestria"
            | "tesededoutorado"
            | "dissertacaodemestrado"
            | "doctoralthesis"
            | "phdthesis"
            | "mastersthesis"
            | "masterthesis"
            | "doctoraldissertation"
            | "trabajodegrado"
            | "trabajofindegrado"
            | "trabajofindemaster"
            | "trabajodefindegrado"
            | "trabajodefindemaster"
            | "trabajodetitulacion"
            | "trabajodeinvestigacion"
            | "trabajodesuficienciaprofesional"
            | "trabalhodeconclusaodecurso"
    ) || [
        "tesispara",
        "tesisque",
        "tesispresentada",
        "tesepara",
        "teseapresentada",
        "dissertacaoapresentada",
        "trabajodegradopresentado",
        "trabajodeinvestigacionpara",
        "trabajodesuficienciaprofesionalpara",
        "memoriapara",
    ]
    .iter()
    .any(|start| line.starts_with(start))
}

// Universidad y facultad ----------------------------------------------------

fn is_institution(line: &str) -> bool {
    let named = regex_is_match!(
        r"(?ix)^(?:la\s+)?(?:pontificia\s+)?universi(?:dad|dade|ty)\b
          | ^[\p{L}\s.-]+\suniversity(?:\s+of\s+[\p{L}\s]+)?$
          | ^instituto\s+(?:tecnol|polit|superior|universit|federal) | ^escuela\s+(?:superior|polit|nacional|militar|naval)
          | ^[\p{L}\s]*institute\s+of\s+technology$",
        line
    );
    // «La universidad pública en el siglo XX» es un título, no una universidad.
    named && is_proper_name(line)
}

fn institution(lines: &[&str]) -> Option<String> {
    let first = lines.iter().position(|line| is_institution(line))?;
    let name = with_continuation(&lines[first..]);
    // «Universidad de Buenos Aires, Facultad de Ingeniería»
    let name = name.split(',').next().unwrap_or(&name);
    Some(calm(name.trim_end_matches('.')))
}

/// Las universidades que nombra el texto, y cuántas veces.
fn universities(pages: &[String]) -> HashMap<String, usize> {
    let mut mentions = HashMap::new();
    let pattern = regex!(
        r"(?x) (?:Pontificia\s+)? Universidade? (?:\s+(?:de|del|do|da|dos|la|las|los|y|e|\p{Lu}\p{Ll}+))* \s+\p{Lu}\p{Ll}+
          | (?:\p{Lu}[\p{L}-]*[\x20\t]+)* University (?:\s+of (?:\s+(?:the|\p{Lu}\p{Ll}+))+)?"
    );
    for page in pages {
        for found in pattern.find_iter(&flowing(page)) {
            let mut words: Vec<&str> = found.as_str().split_whitespace().collect();
            // «At Stanford University», al empezar una frase.
            let opens = |word: &&str| matches!(*word, "The" | "At" | "In" | "From" | "By" | "This");
            words.drain(..words.iter().take_while(|word| opens(word)).count());
            if words.len() > 1 {
                *mentions.entry(words.join(" ")).or_default() += 1;
            }
        }
    }
    mentions
}

/// La universidad puede ser un logotipo en la carátula, o ir en medio de una frase.
/// Las primeras páginas la nombran varias veces.
fn most_mentioned(universities: &HashMap<String, usize>) -> Option<String> {
    // A igual número de menciones, el nombre más largo es el más completo.
    let best = universities
        .iter()
        .max_by_key(|(name, times)| (**times, name.len(), *name));
    best.map(|(name, _)| name.clone())
}

/// «University of Applied Sciences», a secas, es el final de un nombre más largo.
fn whole_name(name: String, universities: &HashMap<String, usize>) -> String {
    let longer = universities.keys().filter(|longer| {
        let before = longer.strip_suffix(name.as_str());
        before.is_some_and(|before| before.ends_with(' '))
    });
    longer
        .max_by_key(|longer| (longer.len(), *longer))
        .cloned()
        .unwrap_or(name)
}

/// El texto con cada párrafo seguido, porque un nombre puede partirse entre dos líneas. Las
/// líneas cortas, como las de una portada, se quedan cada una por su cuenta.
fn flowing(page: &str) -> String {
    // Con el interlineado de una tesis, entre línea y línea puede venir una en blanco.
    let lines = page.lines().map(str::trim).filter(|line| !line.is_empty());
    let lines = lines.map(|line| {
        let is_paragraph = line.chars().count() >= 50;
        format!("{line}{}", if is_paragraph { ' ' } else { '\n' })
    });
    lines.collect()
}

/// Cuanto menor, más se parece a una facultad.
fn faculty_rank(line: &str) -> Option<usize> {
    let kinds = [
        regex_is_match!(r"(?i)^(?:facultad|faculdade|faculty|school)\b", line),
        regex_is_match!(
            r"(?i)^(?:escuela|unidad) de pos(?:t\s?)?grado\b|^graduate school\b",
            line
        ),
        regex_is_match!(r"(?i)^escuela t[ée]cnica superior\b", line),
        regex_is_match!(
            r"(?i)^escuela (?:acad[ée]mic[ao]\s+)?(?:profesional )?de\b|^escuela (?:profesional|acad[ée]mic[ao])\b",
            line
        ),
        regex_is_match!(r"(?i)^(?:departamento|department)\b", line),
    ];
    kinds.iter().position(|matches| *matches)
}

fn faculty(lines: &[&str]) -> Option<String> {
    let ranked = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| Some((faculty_rank(line)?, i)));
    let (_, best) = ranked.min()?;
    Some(calm(
        with_continuation(&lines[best..]).trim_end_matches('.'),
    ))
}

/// La primera línea y las que la completan: «UNIVERSIDAD NACIONAL MAYOR DE» sigue
/// en «SAN MARCOS».
fn with_continuation(lines: &[&str]) -> String {
    let mut text = String::new();
    for line in lines.iter().take(4) {
        let is_unfinished = regex_is_match!(
            r"(?i)(?:^|\s)(?:de|del|la|las|los|el|y|e|en|con|para|da|do|dos|em|of|the|and|for|in)$|[,-]$",
            &text
        );
        let completes =
            regex_is_match!(r"(?i)^(?:de|del|y|e|en|con|menci[óo]n|em|in|with)\s", line);
        if !text.is_empty() && !is_unfinished && !completes {
            break;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line);
    }
    text
}

// Grado ---------------------------------------------------------------------

/// Lo que sigue a «para optar el título de», que puede estar en la línea siguiente.
fn degree_phrase(text: &str) -> Option<&str> {
    let spanish = regex_captures!(
        r"(?ix) \b (?:optar|obtener|obtenci[óo]n|conseguir|alcanzar) \s+ (?:por\s+|a\s+)? (?:del|al|el)? \s* (?:t[íi]tulo|grado)
            (?: \s+ (?:profesional|acad[ée]mico|universitario) )* \s* (?:de\b|en\b)? \s* :? \s* (.*)",
        text
    );
    let portuguese = regex_captures!(
        r"(?i)\bobten[çc][ãa]o\s+do\s+(?:t[íi]tulo|grau)\s+(?:acad[êe]mico\s+)?de\b\s*:?\s*(.*)",
        text
    );
    let english = regex_captures!(r"(?i)\bfor\s+the\s+degree\s+of\b\s*:?\s*(.*)", text);
    spanish.or(portuguese).or(english).map(|(_, degree)| degree)
}

fn degree(lines: &[&str]) -> Option<String> {
    (0..lines.len()).find_map(|i| {
        // La frase misma puede venir partida: «Para optar el Título Profesional» / «de
        // Ingeniero de Minas». Se prueba con una, dos y tres líneas.
        let last = lines.len().min(i + 3);
        let (end, phrase) = (i + 1..=last).find_map(|end| {
            let phrase = lines[i..end].join(" ");
            degree_phrase(&phrase)?;
            Some((end, phrase))
        })?;
        let start = degree_phrase(&phrase)?.trim();
        let mut degree: Vec<&str> = Vec::new();
        if !start.is_empty() {
            degree.push(start);
        }
        degree.extend(lines[end..].iter().take(3).take_while(|line| {
            label(line).is_none()
                && faculty_rank(line).is_none()
                && !regex_is_match!(r"(?i)\buniversi", line)
        }));
        let degree = with_continuation(&degree);
        let degree = regex!(r"(?i)^(?:de|en|of)\s+").replace(&degree, "");
        let degree = degree.trim_matches(|c: char| !c.is_alphanumeric() && c != ')');
        let is_plausible = degree.chars().count() <= 200 && degree.contains(char::is_alphabetic);
        is_plausible.then(|| calm(degree))
    })
}

/// «Maestría en Gestión Pública» o «Master’s Degree Programme in Cybersecurity», en una línea de
/// la portada.
fn is_programme(line: &str) -> bool {
    let named = regex_is_match!(
        r"(?ix)^(?:programa\s+(?:acad[ée]mico\s+)?de\s+)?
          (?: maestr[íi]a | doctorado | mestrado | doutorado | licenciatura | m[áa]ster
            | (?:master|bachelor|doctor)(?:['’]?s)?(?:\s+degree)?(?:\s+program(?:me)?)? )
          \s+(?:en|em|in|of|de)\s+\S",
        line
    );
    // «Maestría en línea: retos de los docentes» es un título.
    let words = line
        .split_whitespace()
        .filter(|word| !matches!(*word, "in" | "for" | "degree" | "program" | "programme"));
    named && is_proper_name(&words.collect::<Vec<_>>().join(" "))
}

/// El programa que nombra la portada, si no dice «para optar el grado de».
fn programme(front: &str) -> Option<String> {
    let lines: Vec<&str> = front
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let first = lines.iter().position(|line| is_programme(line))?;
    let name = with_continuation(&lines[first..]);
    let name = regex!(r"(?i)^programa\s+(?:acad[ée]mico\s+)?de\s+").replace(&name, "");
    Some(calm(name.trim_end_matches('.')))
}

// Personas ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Author,
    Advisor,
    /// Una etiqueta que cierra la lista anterior.
    Other,
}

/// Si la línea empieza por una etiqueta, el papel que anuncia y lo que la sigue.
fn label(line: &str) -> Option<(Role, &str)> {
    let role = |text: &str| {
        let text = squash(text);
        match text.trim_end_matches(|c: char| c.is_ascii_digit()) {
            "autor" | "autora" | "autores" | "autoras" | "autoria" | "tesista" | "tesistas"
            | "bachiller" | "bachilleres" | "presentadopor" | "presentadapor"
            | "presentadospor" | "presentadaspor" | "presenta" | "presentan" | "elaboradopor"
            | "elaboradapor" | "realizadopor" | "realizadapor" | "por" | "sustentante"
            | "sustentantes" | "author" | "authors" | "by" | "submittedby" | "presentedby" => {
                Some(Role::Author)
            }
            "asesor"
            | "asesora"
            | "asesores"
            | "asesoras"
            | "coasesor"
            | "coasesora"
            | "asesordetesis"
            | "asesoradetesis"
            | "asesordelatesis"
            | "docenteasesor"
            | "director"
            | "directora"
            | "directores"
            | "codirector"
            | "codirectora"
            | "directordetesis"
            | "directoradetesis"
            | "directordelatesis"
            | "directoresdetesis"
            | "directordetrabajodegrado"
            | "tutor"
            | "tutora"
            | "tutores"
            | "tutordetesis"
            | "profesorguia"
            | "profesoraguia"
            | "orientador"
            | "orientadora"
            | "orientadores"
            | "coorientador"
            | "coorientadora"
            | "proforientador"
            | "advisor"
            | "advisors"
            | "adviser"
            | "thesisadvisor"
            | "coadvisor"
            | "supervisor"
            | "supervisors"
            | "supervisedby"
            | "dirigidapor"
            | "dirigidopor" => Some(Role::Advisor),
            "jurado"
            | "jurados"
            | "presidente"
            | "secretario"
            | "vocal"
            | "miembros"
            | "lineadeinvestigacion"
            | "dedicatoria"
            | "agradecimiento"
            | "agradecimientos"
            | "comision"
            | "revisores"
            | "indice"
            | "tribunal" => Some(Role::Other),
            _ => None,
        }
    };
    // «Author (authors)».
    let role =
        |text: &str| role(text).or_else(|| role(&regex!(r"\s*\([^)]*\)").replace_all(text, "")));
    if let Some((head, tail)) = line.split_once(':')
        && let Some(role) = role(head)
    {
        return Some((role, tail.trim()));
    }
    if let Some(role) = role(line) {
        return Some((role, ""));
    }
    // «Asesor Dr. Luis Soto», sin dos puntos.
    let (_, head, tail) = regex_captures!(
        r"(?i)^(autora?|asesora?|directora?|orientadora?|tutora?|advisor|supervisor)\s+(.+)$",
        line
    )?;
    parse_person(tail)?;
    Some((role(head)?, tail))
}

/// Las personas que siguen a cada etiqueta de ese papel, en la misma línea o en las
/// siguientes.
fn people(lines: &[&str], wanted: Role) -> Vec<Contributor> {
    let mut found: Vec<Contributor> = Vec::new();
    let mut add = |people: Vec<Contributor>| {
        for person in people {
            if !found.iter().any(|known| same_person(known, &person)) {
                found.push(person);
            }
        }
    };
    for (i, line) in lines.iter().enumerate() {
        // «Professor John R. Smith, Chair»: en inglés dirige quien preside el comité.
        if wanted == Role::Advisor
            && let Some((_, name)) =
                regex_captures!(r"(?i)^(.+?),\s*(?:co-?)?chair(?:man|woman|person)?$", line)
        {
            add(split_people(name));
        }
        let Some((role, inline)) = label(line) else {
            continue;
        };
        if role != wanted {
            continue;
        }
        if !inline.is_empty() {
            let people = split_people(inline);
            if people.is_empty() {
                continue;
            }
            add(people);
        }
        for next in i + 1..lines.len() {
            let people = split_people(lines[next]);
            if people.is_empty() || label(lines[next]).is_some() || is_place(&lines[next..]) {
                break;
            }
            add(people);
        }
        // La carátula interior y la ficha repiten los mismos autores.
        if wanted == Role::Author {
            break;
        }
    }
    found
}

/// Una línea puede traer varios nombres: «Ana Paz y Luis Soto», «Ana Paz; Luis Soto».
fn split_people(text: &str) -> Vec<Contributor> {
    let parts: Vec<_> = text
        .split([';', '/'])
        .flat_map(|part| part.split(" y "))
        .collect();
    let people: Vec<_> = parts.iter().filter_map(|part| parse_person(part)).collect();
    if people.len() == parts.len() {
        return people;
    }
    // «José Ortega y Gasset» es uno solo.
    parse_person(text).into_iter().collect()
}

fn same_person(a: &Contributor, b: &Contributor) -> bool {
    squash(&a.to_string()) == squash(&b.to_string())
}

fn last_year(page: &str) -> Option<u16> {
    let years = regex!(r"\b(?:19[5-9]\d|20\d\d)\b").find_iter(page);
    years.last()?.as_str().parse().ok()
}

#[cfg(test)]
mod tests {
    use std::slice;

    use kento_core::{BlankName, Contributor};

    use super::{Cover, read};

    fn cover(text: &str) -> Cover {
        read(&[text.to_owned()]).unwrap_or_default()
    }

    #[test]
    fn a_peruvian_cover_with_surnames_in_capitals() -> Result<(), BlankName> {
        let found = cover(
            "Universidad Nacional Mayor de San Marcos\nUniversidad del Perú. Decana de América\n\n\
             Facultad de Ingeniería de Sistemas e Informática\nEscuela Profesional de Ingeniería de Sistemas\n\n\
             Sistema web para el control de inventarios\n\nTESIS\n\n\
             Para optar el Título Profesional de Ingeniero de Sistemas\n\n\
             AUTORES\n\nJosé Luis QUISPE MAMANI\n\nAna PAZ DE LA CRUZ\n\n\
             ASESOR\n\nDr. Luis Alberto SOTO VEGA\n\nLima, Perú\n\n2021",
        );
        assert_eq!(
            found,
            Cover {
                institution: Some("Universidad Nacional Mayor de San Marcos".into()),
                faculty: Some("Facultad de Ingeniería de Sistemas e Informática".into()),
                degree: Some("Ingeniero de Sistemas".into()),
                authors: vec![
                    Contributor::person(Some("José Luis"), "Quispe Mamani")?,
                    Contributor::person(Some("Ana"), "Paz de la Cruz")?,
                ],
                advisors: vec![Contributor::person(Some("Luis Alberto"), "Soto Vega")?],
                year: Some(2021),
            }
        );
        Ok(())
    }

    #[test]
    fn a_cover_whose_university_is_a_logo() -> Result<(), BlankName> {
        let pages = [
            "FACULTAD DE INGENIERÍA Y ARQUITECTURA\nESCUELA PROFESIONAL DE INGENIERÍA CIVIL\n\
             Diseño de un pavimento flexible\nTESIS PARA OBTENER EL TÍTULO PROFESIONAL DE:\nIngeniero Civil\n\
             AUTOR:\nQuispe Mamani, José Luis (orcid.org/0000-0002-1825-0097)\n\
             ASESORA:\nMg. Paz Ruiz, Ana (orcid.org/0000-0001-5109-3700)\n\
             LÍNEA DE INVESTIGACIÓN:\nDiseño de Infraestructura Vial\nLIMA – PERÚ\n2022",
            "Declaratoria de autenticidad\nYo, José Quispe, egresado de la Universidad César Vallejo, declaro\n\
             que la Universidad César Vallejo puede publicar. La Universidad de Lima no interviene.",
            "Ficha de datos\nAutor: J. Quispe\nCorreo: j@example.org",
        ];
        let found = read(&pages.map(str::to_owned)).unwrap_or_default();
        assert_eq!(
            found.institution.as_deref(),
            Some("Universidad César Vallejo")
        );
        assert_eq!(
            found.faculty.as_deref(),
            Some("Facultad de Ingeniería y Arquitectura")
        );
        assert_eq!(found.degree.as_deref(), Some("Ingeniero Civil"));
        assert_eq!(
            found.authors,
            [Contributor::person(Some("José Luis"), "Quispe Mamani")?]
        );
        assert_eq!(
            found.advisors,
            [Contributor::person(Some("Ana"), "Paz Ruiz")?]
        );
        assert_eq!(found.year, Some(2022));
        Ok(())
    }

    #[test]
    fn a_mexican_cover_with_spaced_letters_and_broken_lines() -> Result<(), BlankName> {
        let found = cover(
            "UNIVERSIDAD NACIONAL AUTÓNOMA DE\nMÉXICO\nFACULTAD DE INGENIERÍA\nT E S I S\n\
             QUE PARA OBTENER EL TÍTULO DE:\nINGENIERO EN COMPUTACIÓN\nP R E S E N T A :\n\
             MARÍA DEL CARMEN LÓPEZ PÉREZ\nDIRECTOR DE TESIS:\nM.C. JUAN PÉREZ GÓMEZ\nCIUDAD UNIVERSITARIA, 2015",
        );
        assert_eq!(
            found.institution.as_deref(),
            Some("Universidad Nacional Autónoma de México")
        );
        assert_eq!(found.degree.as_deref(), Some("Ingeniero en Computación"));
        assert_eq!(
            found.authors,
            [Contributor::literal("María del Carmen López Pérez")?]
        );
        assert_eq!(found.advisors, [Contributor::literal("Juan Pérez Gómez")?]);
        Ok(())
    }

    #[test]
    fn a_degree_that_takes_several_lines() {
        for (text, degree) in [
            (
                "Para optar el Grado Académico de Magíster en Gestión Pública\nAUTOR",
                "Magíster en Gestión Pública",
            ),
            (
                "Para optar el Grado Académico de Magíster en Ingeniería de Sistemas e\nInformática con mención en\nGestión\nAUTOR",
                "Magíster en Ingeniería de Sistemas e Informática con mención en Gestión",
            ),
            (
                "Tesis presentada para optar al título de Doctor\nen Ciencias Biológicas\nDirector: Ana Paz",
                "Doctor en Ciencias Biológicas",
            ),
            (
                "Para optar el Título Profesional\nde Ingeniero de Minas",
                "Ingeniero de Minas",
            ),
            (
                "Dissertação apresentada para obtenção do título de Mestre em Ciências\nOrientador: Ana Paz",
                "Mestre em Ciências",
            ),
            (
                "in partial fulfillment of the requirements\nfor the degree of\nDoctor of Philosophy in Physics\nby",
                "Doctor of Philosophy in Physics",
            ),
        ] {
            assert_eq!(cover(text).degree.as_deref(), Some(degree), "{text}");
        }
    }

    #[test]
    fn people_on_the_same_line_as_their_label() -> Result<(), BlankName> {
        let found = cover(
            "TRABAJO FIN DE MÁSTER\nAutores: Ana Paz y Luis Soto\nTutor Dr. José Ortega y Gasset\n\
             Codirectora: Rosa Núñez\nMadrid, junio de 2019",
        );
        assert_eq!(
            found.authors,
            [
                Contributor::literal("Ana Paz")?,
                Contributor::literal("Luis Soto")?
            ]
        );
        assert_eq!(
            found.advisors,
            [
                Contributor::literal("José Ortega y Gasset")?,
                Contributor::literal("Rosa Núñez")?
            ]
        );
        assert_eq!(found.year, Some(2019));
        Ok(())
    }

    #[test]
    fn a_brazilian_cover_whose_author_has_no_label() -> Result<(), BlankName> {
        let page = "UNIVERSIDADE DE SÃO PAULO\nFACULDADE DE SAÚDE PÚBLICA\n\n\
                    Qualidade da Água e Mineração Informal\n\nMariana Alves de Souza\n\n\
                    Dissertação apresentada ao Programa de Pós-Graduação\n\
                    para obtenção do título de Mestre em Ciências.\n\n\
                    Orientador: Prof. Dr. João Carlos da Silva\n\nSão Paulo\n2019";
        let mut found = cover(page);
        assert_eq!(
            found.advisors,
            [Contributor::literal("João Carlos da Silva")?]
        );
        assert_eq!(found.authors, []);
        found.guess_author(
            page,
            Some("Qualidade da Água e Mineração Informal"),
            Some("Usuario HP"),
        );
        assert_eq!(
            found.authors,
            [Contributor::literal("Mariana Alves de Souza")?]
        );

        // Con dos nombres sueltos no hay forma de saber cuál es.
        let mut unsure = cover(page);
        let page = format!("Pedro Alves Costa\n{page}");
        unsure.guess_author(&page, Some("Qualidade da Água"), None);
        assert_eq!(unsure.authors, []);
        unsure.guess_author(&page, None, Some("Souza, Mariana Alves de"));
        assert_eq!(
            unsure.authors,
            [Contributor::person(Some("Mariana Alves de"), "Souza")?]
        );
        Ok(())
    }

    #[test]
    fn an_american_cover() -> Result<(), BlankName> {
        let found = cover(
            "Learning to Forecast River Flow\nby\nJane Q. Doe\nA dissertation submitted in partial fulfillment\n\
             of the requirements for the degree of\nDoctor of Philosophy\nin the University of Michigan\n2016\n\
             Doctoral Committee:\nProfessor John R. Smith, Chair\nAssociate Professor Mary Major",
        );
        assert_eq!(found.institution.as_deref(), Some("University of Michigan"));
        assert_eq!(found.degree.as_deref(), Some("Doctor of Philosophy"));
        assert_eq!(found.authors, [Contributor::literal("Jane Q. Doe")?]);
        assert_eq!(found.advisors, [Contributor::literal("John R. Smith")?]);
        Ok(())
    }

    #[test]
    fn a_name_stored_backwards_tells_the_surname() -> Result<(), BlankName> {
        let split = Contributor::person;
        for (shown, stored, expected) in [
            (
                "Tuomas Tiensuu",
                "Tiensuu Tuomas",
                split(Some("Tuomas"), "Tiensuu")?,
            ),
            (
                "José Luis Quispe Mamani",
                "QUISPE MAMANI JOSE LUIS",
                split(Some("José Luis"), "Quispe Mamani")?,
            ),
            // En el mismo orden, o si es de otro, no se sabe más que antes.
            ("Ana Paz", "Ana Paz", Contributor::literal("Ana Paz")?),
            ("Ana Paz", "Usuario HP", Contributor::literal("Ana Paz")?),
        ] {
            let labelled = format!("TESIS\nAUTOR:\n{shown}\nLima\n2021");
            let unlabelled = format!("{shown}\nMinería informal en Puno\nTESIS\nLima\n2021");
            for page in [labelled, unlabelled] {
                let mut found = cover(&page);
                found.guess_author(&page, Some("Minería informal en Puno"), Some(stored));
                assert_eq!(
                    found.authors,
                    slice::from_ref(&expected),
                    "{shown} · {stored}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn a_cover_that_only_names_the_programme() {
        for (line, degree) in [
            (
                "Master’s Degree Programme in Cybersecurity",
                "Master’s Degree Programme in Cybersecurity",
            ),
            (
                "Master of Science in Computer Engineering",
                "Master of Science in Computer Engineering",
            ),
            (
                "PROGRAMA DE MAESTRÍA EN GESTIÓN PÚBLICA",
                "Maestría en Gestión Pública",
            ),
            (
                "Programa Académico de Doctorado en Educación",
                "Doctorado en Educación",
            ),
        ] {
            let found = cover(&format!("Agua y salud\nTESIS\n{line}\nAna Paz\n2021"));
            assert_eq!(found.degree.as_deref(), Some(degree));
            assert!(found.explains(line), "no es el título: {line}");
        }
        // Lo que dice «para optar el grado de» es más preciso.
        let both = "MAESTRÍA EN SALUD\nTESIS\nPara optar el Grado Académico de Magíster en Epidemiología\n2021";
        assert_eq!(
            cover(both).degree.as_deref(),
            Some("Magíster en Epidemiología")
        );
        for title in [
            "Maestría en línea: retos de los docentes",
            "Master data management in small companies",
        ] {
            let found = cover(&format!("{title}\nTESIS\n2021"));
            assert_eq!(found.degree, None);
            assert!(!found.explains(title), "{title}");
        }
    }

    #[test]
    fn a_university_named_only_in_the_text() {
        let institution = |text: &str| {
            let pages = ["Agua y salud\nThesis\n2021", text].map(str::to_owned);
            read(&pages).and_then(|cover| cover.institution)
        };
        for (text, expected) in [
            (
                "This thesis was written during the spring at the South-Eastern Finland\n\n\
                 University of Applied Sciences. The University of Applied Sciences thanks the\n\
                 company. Every University of Applied Sciences in the country has its own rules.",
                "South-Eastern Finland University of Applied Sciences",
            ),
            (
                "Doctor of Philosophy in Computer Science\nUniversity of Michigan",
                "University of Michigan",
            ),
            (
                "At Stanford University we studied it. The research was done with other people.",
                "Stanford University",
            ),
        ] {
            assert_eq!(institution(text).as_deref(), Some(expected));
        }
    }

    #[test]
    fn names_on_the_cover_are_not_the_title() {
        let found =
            cover("TESIS\nAUTOR:\nQuispe Mamani, José (orcid.org/0000-0002-1825-0097)\nLima\n2022");
        assert!(found.explains("Quispe Mamani, José (orcid.org/0000-0002-1825-0097)"));
        assert!(!found.explains("Vida y obra de José María Arguedas"));
    }

    #[test]
    fn an_article_is_not_a_thesis() {
        let article = "Revista de Ingeniería 12 (2020)\nMinería informal en Puno\nJosé Quispe\n\
                       Universidad Nacional del Altiplano, Puno\nResumen\nEsta tesis sostiene que...";
        assert_eq!(read(&[article.to_owned()]), None);
        assert_eq!(read(&[]), None);

        // Un artículo corto que cita una tesis en su bibliografía.
        let body = "El agua de los ríos de la región ".repeat(40);
        let citation = "Quispe, J. (2019). Minería [Tesis para optar el grado de Magíster]. UNA.";
        assert_eq!(read(&[body, citation.to_owned()]), None);
    }

    #[test]
    fn cover_labels_are_told_apart_from_the_title() {
        let cover = Cover::default();
        for label in [
            "UNIVERSIDAD NACIONAL DEL ALTIPLANO",
            "Universidad del Perú. Decana de América",
            "Stanford University",
            "FACULTAD DE INGENIERÍA",
            "T E S I S",
            "Para optar el Título Profesional de Ingeniero",
            "AUTOR:",
            "ASESOR",
        ] {
            assert!(cover.explains(label), "{label}");
        }
        for title in [
            "Sistema web para el control de inventarios",
            "Impacto de la minería en Puno, 2015-2020",
            "La universidad pública en el siglo XX",
            "El director técnico y su equipo",
        ] {
            assert!(!cover.explains(title), "{title}");
        }
    }
}
