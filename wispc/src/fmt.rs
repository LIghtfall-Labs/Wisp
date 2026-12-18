//! `wisp fmt`: re-indents code to two spaces per block level, trims trailing
//! whitespace and collapses runs of blank lines. Comments and line breaks stay as
//! written; continuation lines keep their offset from the line they continue.

use std::collections::BTreeMap;

use crate::diag::Diag;
use crate::lexer;
use crate::token::T;

pub fn format(src: &str) -> Result<String, Diag> {
    let toks = lexer::lex(src, 0)?;
    // line -> block depth, for every line that starts a logical line
    let mut starts: BTreeMap<u32, usize> = BTreeMap::new();
    let (mut depth, mut at_start) = (0usize, true);
    for t in &toks {
        match t.t {
            T::Indent => depth += 1,
            T::Dedent => depth = depth.saturating_sub(1),
            T::Newline => at_start = true,
            T::Eof => {}
            _ if at_start => {
                starts.entry(t.span.line).or_insert(depth);
                at_start = false;
            }
            _ => {}
        }
    }
    let mut out: Vec<String> = vec![];
    let mut delta: i64 = 0;
    let mut blank = false;
    for (i, line) in src.lines().enumerate() {
        let ln = i as u32 + 1;
        let text = line.trim_end();
        let body = text.trim_start();
        if body.is_empty() {
            if !blank && !out.is_empty() {
                out.push(String::new());
            }
            blank = true;
            continue;
        }
        blank = false;
        let old = (text.len() - body.len()) as i64;
        let indent = if let Some(d) = starts.get(&ln) {
            let n = (*d * 2) as i64;
            delta = n - old;
            n
        } else if body.starts_with("//") {
            // a comment line takes the indentation of the code that follows it
            starts.range(ln..).next().map_or(0, |(_, d)| (*d * 2) as i64)
        } else {
            (old + delta).max(0)
        };
        out.push(format!("{}{body}", " ".repeat(indent as usize)));
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    Ok(out.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::format;

    #[test]
    fn reindents_blocks_and_keeps_comments() {
        let src = "widget A   \n    // note\n    @column\n        @text \"a\",\n          size: 2\n\n\n\n    @text \"b\"\n";
        assert_eq!(format(src).unwrap(), "widget A\n  // note\n  @column\n    @text \"a\",\n      size: 2\n\n  @text \"b\"\n");
    }

    #[test]
    fn formatting_is_stable() {
        let src = "widget A\n  @text \"a\"\n";
        assert_eq!(format(src).unwrap(), src);
    }
}
