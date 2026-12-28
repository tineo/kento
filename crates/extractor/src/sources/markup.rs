//! El texto que hay dentro del HTML o el JATS que mandan los servicios.

use std::borrow::Cow;

use lazy_regex::{Captures, regex, regex_is_match, regex_replace_all};

/// El texto en una sola línea: «Efecto en &lt;i&gt;E. coli&lt;/i&gt;» pasa a «Efecto en E. coli».
pub fn one_line(markup: &str) -> String {
    collapse(&decode_entities(&without_tags(&escaped_once(markup))))
}

/// El texto de un abstract, con una línea en blanco entre párrafos.
pub fn paragraphs(markup: &str) -> String {
    // En XML los saltos de línea del original no significan nada.
    let text = collapse(&escaped_once(markup));
    // La fórmula viene dos veces: en LaTeX y en MathML.
    let text = regex_replace_all!(r"<(?:jats:)?tex-math\b.*?</(?:jats:)?tex-math>", &text, "");
    // El encabezado puede ir en versalitas: «A<sc>bstract</sc>».
    let text = regex_replace_all!(r"</?(?:jats:)?(?:sc|bold|italic|b|i)>", &text, "");
    let text = regex_replace_all!(
        r"(?i)<(?:jats:)?title>\s*(?:abstract|summary|resumen|resumo)[\s:.]*</(?:jats:)?title>",
        &text,
        ""
    );
    // Un apartado de un abstract estructurado: «Métodos: ...».
    let text = regex_replace_all!(r"[\s:.]*</(?:jats:)?title>", &text, ": ");
    let text = regex_replace_all!(r"</(?:jats:)?(?:p|list-item)>|<br\s*/?>", &text, "\n");
    let text = decode_entities(&without_tags(&text));
    let paragraphs = text
        .lines()
        .map(collapse)
        .filter(|paragraph| !paragraph.is_empty());
    paragraphs.collect::<Vec<_>>().join("\n\n")
}

/// Algunas editoriales mandan el texto escapado dos veces: `&lt;p&gt;Texto` dentro de
/// un párrafo, o `&amp;lt;` donde iba un signo de menor.
fn escaped_once(markup: &str) -> Cow<'_, str> {
    if regex_is_match!(r"&amp;(?:lt|gt|amp);|&lt;/?[A-Za-z][^<>&]*&gt;", markup) {
        Cow::Owned(decode_entities(markup))
    } else {
        Cow::Borrowed(markup)
    }
}

/// Exige una letra tras el `<`, para no tomar «p < 0,05» por una etiqueta.
fn without_tags(markup: &str) -> String {
    regex_replace_all!(r"</?[A-Za-z][^<>]*>", markup, "").into_owned()
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entities(text: &str) -> String {
    let decoded =
        regex!(r"&(#x?[0-9a-fA-F]+|[a-z]+);").replace_all(text, |found: &Captures<'_>| {
            let character = match &found[1] {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                code => code.strip_prefix('#').and_then(|code| {
                    let number = match code.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => code.parse(),
                    };
                    char::from_u32(number.ok()?)
                }),
            };
            character.map_or_else(|| found[0].to_owned(), String::from)
        });
    decoded.into_owned()
}

#[cfg(test)]
mod tests {
    use super::{one_line, paragraphs};

    #[test]
    fn titles_lose_their_markup() {
        let title = "Feeding habits of fish,\n                    <i>Eleutheronema tetradactylum</i>\n   and more";
        assert_eq!(
            one_line(title),
            "Feeding habits of fish, Eleutheronema tetradactylum and more"
        );
        assert_eq!(
            one_line("CO<sub>2</sub> &amp; H&#8322;O, p &lt; 0.05"),
            "CO2 & H₂O, p < 0.05"
        );
        assert_eq!(one_line("si a < b y c > d"), "si a < b y c > d");
        assert_eq!(one_line("AT&T; &desconocida;"), "AT&T; &desconocida;");
    }

    #[test]
    fn a_plain_abstract() {
        let jats =
            "<jats:title>Abstract</jats:title><jats:p>Twenty‐two\n  beagles were divided.</jats:p>";
        assert_eq!(paragraphs(jats), "Twenty‐two beagles were divided.");
        let jats = "<jats:title>A<jats:sc>bstract</jats:sc></jats:title><jats:p>We study</jats:p>";
        assert_eq!(paragraphs(jats), "We study");
        assert_eq!(paragraphs("Sin etiquetas."), "Sin etiquetas.");
        assert_eq!(paragraphs("<jats:p> </jats:p>"), "");
    }

    #[test]
    fn text_escaped_twice() {
        let jats = "<jats:p>&lt;p&gt;Perfil &lt;em&gt;guardian&lt;/em&gt;&lt;/p&gt;</jats:p>";
        assert_eq!(paragraphs(jats), "Perfil guardian");
        assert_eq!(
            paragraphs("<jats:p>masa (&amp;lt;1 M⊙)</jats:p>"),
            "masa (<1 M⊙)"
        );
        assert_eq!(
            one_line("&lt;i&gt;E. coli&lt;/i&gt; y R&amp;amp;D"),
            "E. coli y R&D"
        );
    }

    #[test]
    fn a_structured_abstract() {
        let jats = "<jats:sec><jats:title>Objetivos</jats:title><jats:p>Medir <jats:italic>x</jats:italic>.</jats:p></jats:sec>\
                    <jats:sec><jats:title>Métodos:</jats:title><jats:p>Se midió <jats:tex-math>$x$</jats:tex-math><mml:math>x</mml:math>.</jats:p></jats:sec>";
        assert_eq!(
            paragraphs(jats),
            "Objetivos: Medir x.\n\nMétodos: Se midió x."
        );
    }
}
