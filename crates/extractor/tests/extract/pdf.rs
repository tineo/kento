//! Escribe PDF mínimos, para no guardar archivos binarios en el repositorio.

use std::fmt::Write;

/// Una línea de texto y su tamaño de letra.
pub type Line<'a> = (u8, &'a str);

/// Un PDF con esa metadata y esas páginas, en Helvetica.
pub fn write(info: &[(&str, &str)], pages: &[&[Line<'_>]]) -> Vec<u8> {
    let kids: Vec<_> = (0..pages.len())
        .map(|n| format!("{} 0 R", 5 + 2 * n))
        .collect();
    let info: String = info
        .iter()
        .map(|(name, value)| format!("/{name} ({})", escape(value)))
        .collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
        format!("<< {info} >>"),
    ];
    for (n, lines) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> >>",
            6 + 2 * n
        ));
        let content = content(lines);
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.chars().count()
        ));
    }

    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (n, object) in objects.iter().enumerate() {
        offsets.push(pdf.chars().count());
        let _ = write!(pdf, "{} 0 obj\n{object}\nendobj\n", n + 1);
    }
    let xref = pdf.chars().count();
    let _ = write!(pdf, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(pdf, "{offset:010} 00000 n ");
    }
    let _ = write!(
        pdf,
        "trailer << /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{xref}\n%%EOF",
        objects.len() + 1
    );
    pdf.chars().map(to_win_ansi).collect()
}

/// Un PDF que pide una contraseña para abrirlo.
pub fn protected() -> Vec<u8> {
    let nobody_knows = "ab".repeat(32);
    let locked = format!(
        "/Root 1 0 R /ID [<ab> <ab>] /Encrypt << /Filter /Standard /V 2 /R 3 /Length 128 \
         /P -4 /O <{nobody_knows}> /U <{nobody_knows}> >>"
    );
    let open = String::from_utf8_lossy(&write(&[], &[&[(12, "Secreto")]])).into_owned();
    open.replace("/Root 1 0 R", &locked).into_bytes()
}

fn content(lines: &[Line<'_>]) -> String {
    let mut content = String::from("BT");
    let mut y = 800.0;
    for (size, text) in lines {
        y -= f32::from(*size) * 1.5;
        let _ = write!(
            content,
            " /F1 {size} Tf 1 0 0 1 60 {y} Tm ({}) Tj",
            escape(text)
        );
    }
    content + " ET"
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// Un byte por carácter, así que contar caracteres es contar bytes.
fn to_win_ansi(c: char) -> u8 {
    match c {
        '’' => 0x92,
        '–' => 0x96,
        '—' => 0x97,
        _ => u8::try_from(c).unwrap_or(b'?'),
    }
}
