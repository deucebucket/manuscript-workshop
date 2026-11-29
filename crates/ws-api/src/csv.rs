//! Minimal CSV writer (RFC 4180 quoting).

fn cell(s: &str) -> String {
    // Neutralise spreadsheet formula injection: a leading = + - @ TAB or CR makes
    // Excel/LibreOffice evaluate the cell, so prefix it with a single quote.
    let guarded;
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        guarded = format!("'{s}");
        guarded.as_str()
    } else {
        s
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub(crate) fn row<S: AsRef<str>>(cells: &[S]) -> String {
    let mut line = cells.iter().map(|c| cell(c.as_ref())).collect::<Vec<_>>().join(",");
    line.push_str("\r\n");
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutralises_formula_cells() {
        assert_eq!(row(&["=1+1", "@SUM(A1)", "-2", "ok"]), "'=1+1,'@SUM(A1),'-2,ok\r\n");
    }

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(row(&["a", "b,c", "d\"e"]), "a,\"b,c\",\"d\"\"e\"\r\n");
    }
}
