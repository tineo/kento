//! Lo que se escribe en la terminal.

use std::{ffi::OsString, path::PathBuf};

use kento_core::{Field, ItemId, Source};
use kento_export::Format;
use kento_web::PANEL_PORT;
use lexopt::Arg;

use crate::text;

pub const HELP: &str = "\
Gestiona tus artículos y tesis en tu propio equipo.

Uso: kento [--library CARPETA] ORDEN

  ui                    Abre la biblioteca en el navegador (con --port, en ese puerto)

Añadir y encontrar
  add PDF...            Añade PDF y busca su metadata (con --offline, sin internet)
  list                  Muestra todas las obras
  search PALABRA...     Busca en títulos, autores, resúmenes y el texto de los PDF
  open OBRA             Abre su PDF

Revisar
  show OBRA             Muestra de dónde salió cada dato, qué falta y a qué se parece
  use OBRA DATO FUENTE  Usa lo que dice otra fuente, como en: kento use 3 fecha pdf
  edit OBRA DATO VALOR  Corrige un dato: kento edit 3 autores \"Paz, Ana; Rey, Luis\"
  confirm OBRA          Da por buena su metadata
  reopen OBRA           La deja otra vez sin confirmar
  refresh OBRA...       Vuelve a preguntar por ella; respeta lo que hayas cambiado
  remove OBRA           La borra de la biblioteca, con su PDF

Posibles copias
  duplicates            Muestra las obras que podrían ser la misma
  merge OBRA OTRA       Une dos que son la misma: se queda la primera
  distinct OBRA OTRA    Deja de avisar de que esas dos se parecen

Citar
  export [OBRA...]      Escribe las referencias en BibTeX o, con --csl, en CSL-JSON: de
                        toda la biblioteca, de esas obras o, con --confirmed, de las
                        confirmadas. Para guardarlas: kento export > referencias.bib

Google Drive
  login CREDENCIALES    Inicia sesión, con el JSON que descargas de Google Cloud
  backup                Sube lo que falte
  restore [COPIA]       Rehace la biblioteca, o baja los PDF que le falten

OBRA es el número que muestran `list` y `search`. La biblioteca está en ~/Kento, salvo
que indiques otra carpeta con --library o en la variable KENTO_LIBRARY. El navegador es
el de siempre, salvo que indiques otro, como chrome o firefox, con --browser o en la
variable KENTO_BROWSER.
";

#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub library: Option<PathBuf>,
    pub command: Command,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Ui {
        /// Cero para que lo elija el sistema.
        port: u16,
        browser: Option<OsString>,
    },
    Add {
        pdfs: Vec<PathBuf>,
        offline: bool,
    },
    List,
    Search(String),
    Open(ItemId),
    Show(ItemId),
    Use {
        item: ItemId,
        field: Field,
        source: Source,
    },
    Edit {
        item: ItemId,
        field: Field,
        value: String,
    },
    Confirm(ItemId),
    Reopen(ItemId),
    Refresh(Vec<ItemId>),
    Remove {
        item: ItemId,
        /// Sin preguntar.
        sure: bool,
    },
    Duplicates,
    Merge {
        keep: ItemId,
        discard: ItemId,
        /// Sin preguntar.
        sure: bool,
    },
    Distinct(ItemId, ItemId),
    Export {
        what: Selection,
        format: Format,
    },
    Login {
        credentials: PathBuf,
        browser: Option<OsString>,
    },
    Backup,
    /// Qué copia, contando desde la más reciente.
    Restore(Option<usize>),
}

/// Qué obras exportar.
#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    All,
    Confirmed,
    Only(Vec<ItemId>),
}

/// Las opciones, de momento sin saber si van con la orden.
#[derive(Default)]
struct Options {
    port: Option<u16>,
    browser: Option<OsString>,
    offline: bool,
    yes: bool,
    csl: bool,
    confirmed: bool,
}

/// Lee lo que sigue a `kento`. El error es un mensaje para quien lo escribió.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut parser = lexopt::Parser::from_args(args);
    let mut library = None;
    let mut options = Options::default();
    let mut words = Vec::new();
    while let Some(arg) = parser.next().map_err(|error| error.to_string())? {
        match arg {
            Arg::Short('h') | Arg::Long("help") => return Ok(alone(Command::Help)),
            Arg::Short('V') | Arg::Long("version") => return Ok(alone(Command::Version)),
            Arg::Long("offline") => options.offline = true,
            Arg::Long("yes") => options.yes = true,
            Arg::Long("csl") => options.csl = true,
            Arg::Long("confirmed") => options.confirmed = true,
            Arg::Long("library") => {
                let folder = parser
                    .value()
                    .map_err(|_| "falta la carpeta de --library")?;
                library = Some(PathBuf::from(folder));
            }
            Arg::Long("port") => {
                let value = parser.value().map_err(|_| "falta el número de --port")?;
                let number = value.to_str().and_then(|value| value.parse().ok());
                let number = number.ok_or("--port es un número, como 8080")?;
                if number == PANEL_PORT {
                    return Err(format!(
                        "el puerto {PANEL_PORT} es el del panel de Google Docs: elige otro"
                    ));
                }
                options.port = Some(number);
            }
            Arg::Long("browser") => {
                let name = parser.value().map_err(|_| "falta el nombre de --browser")?;
                options.browser = Some(name);
            }
            Arg::Value(word) => words.push(word),
            Arg::Short(option) => return Err(format!("no existe la opción «-{option}»")),
            Arg::Long(option) => return Err(format!("no existe la opción «--{option}»")),
        }
    }

    let mut words = words.into_iter();
    let Some(name) = words.next() else {
        return Ok(alone(Command::Help));
    };
    let name = name.to_string_lossy();
    let command = read(&name, words.collect(), &options)?;
    let browses = matches!(command, Command::Ui { .. } | Command::Login { .. });
    let exports = matches!(command, Command::Export { .. });
    let asks = matches!(command, Command::Merge { .. } | Command::Remove { .. });
    for (option, given, belongs) in [
        (
            "port",
            options.port.is_some(),
            matches!(command, Command::Ui { .. }),
        ),
        ("browser", options.browser.is_some(), browses),
        (
            "offline",
            options.offline,
            matches!(command, Command::Add { .. }),
        ),
        ("yes", options.yes, asks),
        ("csl", options.csl, exports),
        ("confirmed", options.confirmed, exports),
    ] {
        if given && !belongs {
            return Err(format!("«{name}» no tiene la opción --{option}"));
        }
    }
    Ok(Args { library, command })
}

const fn alone(command: Command) -> Args {
    Args {
        library: None,
        command,
    }
}

fn read(name: &str, rest: Vec<OsString>, options: &Options) -> Result<Command, String> {
    let texts: Vec<_> = rest.iter().map(|word| word.to_string_lossy()).collect();
    let texts: Vec<&str> = texts.iter().map(AsRef::as_ref).collect();
    Ok(match (name, texts.as_slice()) {
        ("help", _) => Command::Help,
        ("ui", []) => Command::Ui {
            port: options.port.unwrap_or(0),
            browser: options.browser.clone(),
        },
        ("add", [_, ..]) => Command::Add {
            pdfs: rest.into_iter().map(PathBuf::from).collect(),
            offline: options.offline,
        },
        ("list", []) => Command::List,
        ("search", [_, ..]) => Command::Search(texts.join(" ")),
        ("open", [item]) => Command::Open(id(item)?),
        ("show", [item]) => Command::Show(id(item)?),
        ("use", [item, field, source]) => Command::Use {
            item: id(item)?,
            field: read_field(field)?,
            source: Source::parse(&source.to_lowercase()).ok_or_else(|| {
                let sources = Source::ALL.iter().map(|source| source.as_str());
                not_one_of(source, "una fuente", sources)
            })?,
        },
        ("edit", [item, field, value @ ..]) if !value.is_empty() => {
            let field = read_field(field)?;
            Command::Edit {
                item: id(item)?,
                field,
                value: text::written(field, &value.join(" ")),
            }
        }
        ("confirm", [item]) => Command::Confirm(id(item)?),
        ("reopen", [item]) => Command::Reopen(id(item)?),
        ("refresh", items @ [_, ..]) => Command::Refresh(ids(items)?),
        ("remove", [item]) => Command::Remove {
            item: id(item)?,
            sure: options.yes,
        },
        ("duplicates", []) => Command::Duplicates,
        ("merge", [keep, discard]) => Command::Merge {
            keep: id(keep)?,
            discard: id(discard)?,
            sure: options.yes,
        },
        ("distinct", [a, b]) => Command::Distinct(id(a)?, id(b)?),
        ("export", items) => Command::Export {
            what: match (items, options.confirmed) {
                ([], false) => Selection::All,
                ([], true) => Selection::Confirmed,
                (items, false) => Selection::Only(ids(items)?),
                (_, true) => {
                    return Err("con --confirmed no se indica ninguna obra: van todas las \
                                confirmadas"
                        .to_owned());
                }
            },
            format: if options.csl {
                Format::CslJson
            } else {
                Format::Bibtex
            },
        },
        ("login", [_]) => match rest.into_iter().next() {
            Some(path) => Command::Login {
                credentials: path.into(),
                browser: options.browser.clone(),
            },
            None => Command::Help,
        },
        ("backup", []) => Command::Backup,
        ("restore", []) => Command::Restore(None),
        ("restore", [copy]) => match copy.parse() {
            Ok(copy) if copy > 0 => Command::Restore(Some(copy)),
            _ => return Err(format!("«{copy}» no es el número de una copia")),
        },
        _ => return Err(usage(name)),
    })
}

fn id(text: &str) -> Result<ItemId, String> {
    let number = text.parse().map(ItemId);
    number.map_err(|_| format!("«{text}» no es el número de una obra"))
}

fn ids(texts: &[&str]) -> Result<Vec<ItemId>, String> {
    texts.iter().map(|text| id(text)).collect()
}

fn read_field(name: &str) -> Result<Field, String> {
    text::field(name).ok_or_else(|| not_one_of(name, "un dato", text::fields()))
}

fn not_one_of<'a>(text: &str, what: &str, valid: impl Iterator<Item = &'a str>) -> String {
    let valid: Vec<&str> = valid.collect();
    format!("«{text}» no es {what}. Puede ser: {}", valid.join(", "))
}

/// Cómo se usa esa orden, sacado de la ayuda para no escribirlo dos veces.
fn usage(name: &str) -> String {
    let line = HELP.lines().find_map(|line| {
        let line = line.strip_prefix("  ")?;
        let usage = line.split("  ").next()?;
        (usage.split(' ').next() == Some(name)).then_some(usage)
    });
    match line {
        Some(line) => format!("se usa así: kento {line}"),
        None => format!("no existe la orden «{name}». `kento help` muestra las que hay"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kento_core::{Field, ItemId, Source};
    use kento_export::Format;

    use super::{Args, Command, HELP, Selection, parse};

    fn read(line: &str) -> Result<Args, String> {
        parse(line.split_whitespace().map(Into::into))
    }

    fn command(line: &str) -> Result<Command, String> {
        read(line).map(|args| args.command)
    }

    #[test]
    fn every_command_is_understood() {
        let (three, seven) = (ItemId(3), ItemId(7));
        let pdfs = vec![PathBuf::from("a.pdf"), "b.pdf".into()];
        for (line, expected) in [
            ("", Command::Help),
            ("help add", Command::Help),
            ("list -h", Command::Help),
            ("--version", Command::Version),
            (
                "add a.pdf b.pdf",
                Command::Add {
                    pdfs: pdfs.clone(),
                    offline: false,
                },
            ),
            (
                "add a.pdf --offline b.pdf",
                Command::Add {
                    pdfs,
                    offline: true,
                },
            ),
            (
                "ui",
                Command::Ui {
                    port: 0,
                    browser: None,
                },
            ),
            (
                "ui --port 8080 --browser firefox",
                Command::Ui {
                    port: 8080,
                    browser: Some("firefox".into()),
                },
            ),
            ("list", Command::List),
            (
                "search red neuronal",
                Command::Search("red neuronal".into()),
            ),
            ("open 3", Command::Open(three)),
            ("show 3", Command::Show(three)),
            (
                "use 3 fecha pdf",
                Command::Use {
                    item: three,
                    field: Field::Date,
                    source: Source::Pdf,
                },
            ),
            (
                "use 3 TITULO Crossref",
                Command::Use {
                    item: three,
                    field: Field::Title,
                    source: Source::Crossref,
                },
            ),
            (
                "edit 3 fecha 2021-05",
                Command::Edit {
                    item: three,
                    field: Field::Date,
                    value: "2021-05".into(),
                },
            ),
            (
                "edit 3 titulo Agua y oro",
                Command::Edit {
                    item: three,
                    field: Field::Title,
                    value: "Agua y oro".into(),
                },
            ),
            (
                "edit 3 tipo Tesis",
                Command::Edit {
                    item: three,
                    field: Field::ItemType,
                    value: "thesis".into(),
                },
            ),
            ("confirm 3", Command::Confirm(three)),
            ("reopen 3", Command::Reopen(three)),
            ("refresh 3 7", Command::Refresh(vec![three, seven])),
            (
                "remove 3",
                Command::Remove {
                    item: three,
                    sure: false,
                },
            ),
            (
                "export",
                Command::Export {
                    what: Selection::All,
                    format: Format::Bibtex,
                },
            ),
            (
                "export 3 7 --csl",
                Command::Export {
                    what: Selection::Only(vec![three, seven]),
                    format: Format::CslJson,
                },
            ),
            (
                "export --confirmed",
                Command::Export {
                    what: Selection::Confirmed,
                    format: Format::Bibtex,
                },
            ),
            ("duplicates", Command::Duplicates),
            (
                "merge 3 7",
                Command::Merge {
                    keep: three,
                    discard: seven,
                    sure: false,
                },
            ),
            (
                "merge --yes 3 7",
                Command::Merge {
                    keep: three,
                    discard: seven,
                    sure: true,
                },
            ),
            ("distinct 3 7", Command::Distinct(three, seven)),
            (
                "login c.json",
                Command::Login {
                    credentials: "c.json".into(),
                    browser: None,
                },
            ),
            (
                "login --browser=chrome c.json",
                Command::Login {
                    credentials: "c.json".into(),
                    browser: Some("chrome".into()),
                },
            ),
            ("backup", Command::Backup),
            ("restore", Command::Restore(None)),
            ("restore 2", Command::Restore(Some(2))),
        ] {
            assert_eq!(command(line), Ok(expected), "{line}");
        }
    }

    #[test]
    fn the_library_can_go_anywhere_in_the_line() {
        for line in ["--library x list", "list --library x", "--library=x list"] {
            assert_eq!(
                read(line).ok().and_then(|args| args.library),
                Some("x".into()),
                "{line}"
            );
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for (line, message) in [
            (
                "borrar",
                "no existe la orden «borrar». `kento help` muestra las que hay",
            ),
            ("add", "se usa así: kento add PDF..."),
            ("list todo", "se usa así: kento list"),
            ("merge 3", "se usa así: kento merge OBRA OTRA"),
            ("show uno", "«uno» no es el número de una obra"),
            ("restore 0", "«0» no es el número de una copia"),
            ("list --todo", "no existe la opción «--todo»"),
            ("list -x", "no existe la opción «-x»"),
            ("list --offline", "«list» no tiene la opción --offline"),
            ("backup --yes", "«backup» no tiene la opción --yes"),
            ("list --csl", "«list» no tiene la opción --csl"),
            ("list --confirmed", "«list» no tiene la opción --confirmed"),
            ("remove", "se usa así: kento remove OBRA"),
            ("export todo", "«todo» no es el número de una obra"),
            (
                "export 3 --confirmed",
                "con --confirmed no se indica ninguna obra: van todas las confirmadas",
            ),
            ("list --library", "falta la carpeta de --library"),
            ("ui 3", "se usa así: kento ui"),
            ("ui --port", "falta el número de --port"),
            ("ui --port mil", "--port es un número, como 8080"),
            (
                "ui --port 5686",
                "el puerto 5686 es el del panel de Google Docs: elige otro",
            ),
            ("list --port 8080", "«list» no tiene la opción --port"),
            ("ui --browser", "falta el nombre de --browser"),
            (
                "list --browser firefox",
                "«list» no tiene la opción --browser",
            ),
            (
                "use 3 fecha google",
                "«google» no es una fuente. Puede ser: crossref, openalex, arxiv, pdf",
            ),
        ] {
            assert_eq!(command(line), Err(message.to_owned()), "{line}");
        }
        assert!(command("use 3 color pdf").is_err_and(|error| error.contains("título, autores")));
    }

    #[test]
    fn the_help_fits_in_a_terminal() {
        assert!(HELP.lines().all(|line| line.chars().count() <= 88));
    }
}
