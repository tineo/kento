//! El instalador, `install.sh`.

/// El `sh` de macOS toma los puntos suspensivos o una letra con tilde por parte del nombre de
/// la variable que tengan delante; el de Linux, no. Con llaves, los dos entienden lo mismo.
#[test]
fn variables_are_kept_apart_from_other_letters() {
    let script = include_str!("../../../install.sh");
    for (number, line) in script.lines().enumerate() {
        for (at, _) in line.match_indices('$') {
            let rest = &line[at + 1..];
            let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
            let after = rest.trim_start_matches(is_name);
            let is_variable = after.len() < rest.len();
            assert!(
                !is_variable || !after.starts_with(|c: char| !c.is_ascii()),
                "línea {}: {line}",
                number + 1
            );
        }
    }
}
