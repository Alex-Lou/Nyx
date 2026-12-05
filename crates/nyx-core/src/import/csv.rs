//! Parseur CSV minimal : guillemets, `""` échappé, séparateurs et retours à
//! la ligne dans les champs, CRLF (et CR seul), BOM UTF-8. Séparateur
//! virgule par défaut ; [`sniff_delimiter`] reconnaît aussi `;` et la
//! tabulation (exports régionaux, fichiers réenregistrés par un tableur).

/// Découpe un CSV (séparé par des virgules) en lignes de champs. Les lignes
/// totalement vides sont ignorées.
pub fn parse(input: &str) -> Vec<Vec<String>> {
    parse_with(input, ',')
}

/// Séparateur probable : celui (`,`, `;` ou tabulation) le plus présent
/// hors guillemets dans la première ligne ; la virgule en cas d'égalité.
pub fn sniff_delimiter(input: &str) -> char {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let (mut quoted, mut counts) = (false, [0usize; 3]);
    for c in input.chars() {
        match c {
            '"' => quoted = !quoted,
            '\n' | '\r' if !quoted => break,
            ',' if !quoted => counts[0] += 1,
            ';' if !quoted => counts[1] += 1,
            '\t' if !quoted => counts[2] += 1,
            _ => {}
        }
    }
    let best = (0..3).max_by_key(|&i| (counts[i], usize::from(i == 0))).unwrap_or(0);
    if counts[best] == 0 { ',' } else { [',', ';', '\t'][best] }
}

/// Comme [`parse`], avec le séparateur `delim`. Un guillemet ouvert jamais
/// refermé (fichier tronqué) garde le reste du fichier dans le champ, sans
/// erreur : l'appelant écarte la ligne si elle est inutilisable.
pub fn parse_with(input: &str, delim: char) -> Vec<Vec<String>> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            c if c == delim => row.push(std::mem::take(&mut field)),
            // CRLF : le \n qui suit clôt la ligne ; CR seul (ancien Mac) aussi.
            '\r' if chars.peek() == Some(&'\n') => {}
            '\r' | '\n' => end_row(&mut rows, &mut row, &mut field),
            _ => field.push(c),
        }
    }
    end_row(&mut rows, &mut row, &mut field); // dernière ligne sans \n
    rows
}

fn end_row(rows: &mut Vec<Vec<String>>, row: &mut Vec<String>, field: &mut String) {
    if row.is_empty() && field.is_empty() {
        return; // ligne vide
    }
    row.push(std::mem::take(field));
    rows.push(std::mem::take(row));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(v: &[&[&str]]) -> Vec<Vec<String>> {
        v.iter().map(|l| l.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn simple() {
        assert_eq!(parse("a,b\n1,2\n"), r(&[&["a", "b"], &["1", "2"]]));
    }
    #[test]
    fn crlf_and_no_trailing_newline() {
        assert_eq!(parse("a,b\r\n1,2"), r(&[&["a", "b"], &["1", "2"]]));
    }
    #[test]
    fn bom_stripped() {
        assert_eq!(parse("\u{feff}a,b\n"), r(&[&["a", "b"]]));
    }
    #[test]
    fn quoted_comma_quote_and_newline() {
        let got = parse("x,\"a,b\",\"say \"\"hi\"\"\",\"l1\nl2\"\n");
        assert_eq!(got, r(&[&["x", "a,b", "say \"hi\"", "l1\nl2"]]));
    }
    #[test]
    fn quoted_crlf_kept_in_field() {
        assert_eq!(parse("a,\"l1\r\nl2\"\r\n"), r(&[&["a", "l1\r\nl2"]]));
    }
    #[test]
    fn empty_fields_and_blank_lines() {
        assert_eq!(parse("a,,c\n\n,,\n"), r(&[&["a", "", "c"], &["", "", ""]]));
    }
    #[test]
    fn empty_input() {
        assert!(parse("").is_empty());
    }
    #[test]
    fn semicolon_and_tab_sniffed() {
        assert_eq!(sniff_delimiter("\u{feff}a;b;c\n1,2;3\n"), ';');
        assert_eq!(sniff_delimiter("a\tb\tc\n"), '\t');
        assert_eq!(sniff_delimiter("\"x;y\",b\n"), ',', "séparateur entre guillemets ignoré");
        assert_eq!(sniff_delimiter("a,b;c\n"), ',', "égalité : virgule");
        assert_eq!(sniff_delimiter("seul\n"), ',');
        assert_eq!(sniff_delimiter(""), ',');
        assert_eq!(parse_with("a;\"b;c\"\r\n1;2", ';'), r(&[&["a", "b;c"], &["1", "2"]]));
    }
    #[test]
    fn lone_cr_ends_row() {
        assert_eq!(parse("a,b\r1,2\r"), r(&[&["a", "b"], &["1", "2"]]));
    }
    #[test]
    fn unterminated_quote_does_not_panic() {
        assert_eq!(parse("a,b\n1,\"2\n3,4"), r(&[&["a", "b"], &["1", "2\n3,4"]]));
    }
    #[test]
    fn unicode_kept() {
        assert_eq!(parse("é,日本\n"), r(&[&["é", "日本"]]));
    }
}
