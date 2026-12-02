//! Every Russian string in the program code must have an English pair: it has to be the first argument of
//! tr("ru", "en") / lformat!("ru", "en", ...) / lprintln! / leprintln! (or the second argument of tr — the
//! "switch to Russian" hint). A Russian string anywhere else shows up in Russian in the English interface.
//! Skipped: comments, test code (from `#[cfg(test)]` to the end of the file), and the ALLOWED list below.
use std::path::{Path, PathBuf};

/// Russian strings that are data, not interface text: (file, string, why).
const ALLOWED: &[(&str, &str, &str)] = &[
	("compare_gui.rs", r"Служебные коды\tфайл\t{}", "key of the 'Not an error' list, saved in settings: must not depend on the UI language"),
	("compare_gui.rs", r"Не переведено\t\t{t}", "key of the 'Not an error' list, saved in settings"),
	("compare.rs", "коммент", "column names recognised in the user's dictionary files"),
	("compare.rs", "комментарий", "same"),
	("compare.rs", "примечание", "same"),
	("compare.rs", "Английский", "column header recognised in the user's .xlsx dictionary"),
	("compare.rs", "Русский", "same"),
	("compare.rs", "Итоговый вариант", "same"),
	("compare.rs", "Финальный", "same"),
	("compare.rs", "японский", "key of the Japanese text in the user's JSON dictionary"),
	("compare.rs", "Японск", "column header recognised in the user's .xlsx dictionary"),
];

const OK_BEFORE: &[&str] = &["tr(", "trn(", "lformat!(", "lprintln!(", "leprintln!("];

fn has_cyrillic(s: &str) -> bool {
	s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

struct Lit {
	start: usize,
	end: usize,
	text: String,
}

/// String literals of a Rust file (normal and raw), comments and char literals skipped.
fn literals(src: &str) -> Vec<Lit> {
	let b = src.as_bytes();
	let mut out = Vec::new();
	let mut i = 0;
	while i < b.len() {
		if b[i..].starts_with(b"//") {
			i = src[i..].find('\n').map_or(b.len(), |e| i + e);
			continue;
		}
		if b[i..].starts_with(b"/*") {
			i = src[i + 2..].find("*/").map_or(b.len(), |e| i + 2 + e + 2);
			continue;
		}
		if b[i] == b'\'' {
			// char literal ('a', '\n', '\'') or a lifetime
			let rest = &src[i + 1..];
			let mut ch = rest.chars();
			match (ch.next(), ch.next(), ch.next()) {
				(Some('\\'), Some(_), Some('\'')) => i += 4,
				(Some(c), Some('\''), _) => i += 2 + c.len_utf8(),
				_ => i += 1,
			}
			continue;
		}
		let prev_ident = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
		if !prev_ident && (b[i] == b'r' || (b[i] == b'b' && b.get(i + 1) == Some(&b'r'))) {
			let mut j = i + if b[i] == b'b' { 2 } else { 1 };
			let h0 = j;
			while j < b.len() && b[j] == b'#' {
				j += 1;
			}
			if j < b.len() && b[j] == b'"' && (b[i] != b'r' || true) {
				let close = format!("\"{}", "#".repeat(j - h0));
				if let Some(e) = src[j + 1..].find(&close) {
					let end = j + 1 + e + close.len();
					out.push(Lit { start: i, end, text: src[j + 1..j + 1 + e].to_string() });
					i = end;
					continue;
				}
			}
		}
		if b[i] == b'"' {
			let mut j = i + 1;
			while j < b.len() && b[j] != b'"' {
				j += if b[j] == b'\\' { 2 } else { 1 };
			}
			out.push(Lit { start: i, end: j + 1, text: src[i + 1..j.min(b.len())].to_string() });
			i = j + 1;
			continue;
		}
		i += 1;
	}
	out
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
	for e in std::fs::read_dir(dir).unwrap().flatten() {
		let p = e.path();
		if p.is_dir() {
			rs_files(&p, out);
		} else if p.extension().is_some_and(|x| x == "rs") {
			out.push(p);
		}
	}
}

/// Problems in one file: (line, string).
fn check_file(name: &str, src: &str) -> Vec<(usize, String)> {
	let code_end = src.find("#[cfg(test)]").unwrap_or(src.len());
	let lits = literals(src);
	let mut bad = Vec::new();
	let mut prev_first_arg = false;
	let mut prev_end = 0;
	for l in &lits {
		let before = src[..l.start].trim_end();
		let first_arg = OK_BEFORE.iter().any(|m| before.ends_with(m));
		// second argument of tr("…", "…"): only a comma between it and a first argument
		let second_arg = prev_first_arg && src[prev_end..l.start].trim() == ",";
		if l.start < code_end && has_cyrillic(&l.text) && !first_arg && !second_arg {
			let allowed = ALLOWED.iter().any(|(f, s, _)| name.ends_with(f) && l.text == *s);
			if !allowed {
				bad.push((src[..l.start].matches('\n').count() + 1, l.text.clone()));
			}
		}
		prev_first_arg = first_arg;
		prev_end = l.end;
	}
	bad
}

#[test]
fn russian_text_has_english_pair() {
	let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
	let mut files = Vec::new();
	rs_files(&src_dir, &mut files);
	files.sort();
	assert!(files.len() > 5, "no sources found in {}", src_dir.display());
	let mut report = Vec::new();
	for f in &files {
		let name = f.strip_prefix(&src_dir).unwrap().to_string_lossy().replace('\\', "/");
		let src = std::fs::read_to_string(f).unwrap();
		for (line, text) in check_file(&name, &src) {
			report.push(format!("{name}:{line}: \"{text}\""));
		}
	}
	assert!(report.is_empty(), "Russian text without an English pair (wrap it in tr(\"ru\", \"en\") or lformat!):\n{}", report.join("\n"));
}

#[test]
fn the_check_itself_works() {
	// a bare Russian string is found; tr / lformat / the second argument of tr / comments / test code are not
	let src = "fn a() {\n let x = \"Привет\";\n let y = tr(\"Да\", \"Yes\");\n let z = tr(\"Switch\", \"Переключить\");\n // \"Комментарий\"\n let w = lformat!(\"Файл {n}\", \"File {n}\");\n let c = 'ё';\n}\n#[cfg(test)]\nmod t { const S: &str = \"Тест\"; }\n";
	let bad = check_file("x.rs", src);
	assert_eq!(bad, vec![(2, "Привет".to_string())]);
}
