//! Binary JSON of Sky 1st / 2nd Chapter (`.lay`, `scene/*.json`, `.vfx`, `.mi`, `misc/*.json`) ↔ text JSON.
//!
//! Binary file:
//! ```text
//! 0x00 "JSON", u32 0, u64 offset of the root value (= end of the key table)
//! 0x10 key table: { u32 hash; name\0 } in a row (the first key is empty, hash FFFFFFFF)
//! value: a type byte; if bit 0x10 is not set, a u32 offset of the key entry; then the data:
//!   0 null, 2 UTF-8 string\0, 3 number f64, 6 boolean (1 byte: 0 or 1),
//!   4 object / 5 array: u32 N, N × u32 absolute offsets of the members, then the members themselves.
//! Type 1 doesn't occur in the game files; such a file is left as it is.
//! ```
//! Members are stored in document order, while an object's offset table is sorted by key hash.
//! The hash algorithm is unknown, so the key table with its hashes is written into the text (`"keys"`) and taken from
//! there when building. Decompiling checks itself: the text must build into the same file byte for byte.
//!
//! Text:
//! ```text
//! { "kiseki": "liberl-bjson", "data": <value>, "keys": [["", 4294967295], ["Layout", 3261698347], …] }
//! ```
//!
//! Двоичный JSON Sky 1st / 2nd Chapter (`.lay`, `scene/*.json`, `.vfx`, `.mi`, `misc/*.json`) ↔ текстовый JSON.
//!
//! Двоичный файл:
//! ```text
//! 0x00 "JSON", u32 0, u64 смещение корневого значения (= конец таблицы ключей)
//! 0x10 таблица ключей: { u32 хеш; имя\0 } подряд (первый ключ пустой, хеш FFFFFFFF)
//! значение: байт типа; если бит 0x10 не стоит — u32 смещение записи ключа; дальше данные:
//! 0 null, 2 строка UTF-8\0, 3 число f64, 6 логическое (1 байт: 0 или 1),
//! 4 объект / 5 массив: u32 N, N × u32 абсолютные смещения членов, затем сами члены.
//! Тип 1 в файлах игры не встречается — такой файл остаётся как есть.
//! ```
//! Члены лежат в файле в порядке документа, а таблица смещений объекта отсортирована по хешу ключа.
//! Алгоритм хеша неизвестен, поэтому таблица ключей с хешами записывается в текст (`"keys"`) и при сборке
//! берётся оттуда. Разборка проверяет себя: текст должен собираться в тот же файл байт в байт.
//!
//! Текст:
//! ```text
//! { "kiseki": "liberl-bjson", "data": <значение>, "keys": [["", 4294967295], ["Layout", 3261698347], …] }
//! ```

#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
pub const MAGIC: &str = "liberl-bjson";

#[derive(Debug, Clone, PartialEq)]
enum V {
	Null,
	Bool(u8),
	Str(String),
	Num(f64),
	Obj(Vec<(String, V)>),
	Arr(Vec<V>),
}

pub fn is_bjson(d: &[u8]) -> bool {
	d.len() >= 0x10 && d.starts_with(b"JSON") && d[4..8] == [0, 0, 0, 0]
}

struct Rd<'a> {
	d: &'a [u8],
	/// offset of a key entry -> index in the key table
	///
	/// смещение записи ключа -> индекс в таблице ключей
	keys: std::collections::HashMap<u32, usize>,
	names: Vec<(String, u32)>,
	depth: usize,
}

impl Rd<'_> {
	fn u32(&self, at: usize) -> Result<u32, String> {
		self.d.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| lformat!("выход за конец файла ({at:#x})", "past the end of the file ({at:#x})"))
	}
	fn cstr(&self, at: usize) -> Result<(String, usize), String> {
		let rest = self.d.get(at..).ok_or(tr("выход за конец файла", "past the end of the file"))?;
		let n = rest.iter().position(|&b| b == 0).ok_or(tr("строка без конца", "unterminated string"))?;
		let s = std::str::from_utf8(&rest[..n]).map_err(|_| lformat!("строка не UTF-8 ({at:#x})", "string is not UTF-8 ({at:#x})"))?;
		Ok((s.to_string(), at + n + 1))
	}
	/// value at an offset: (key, an index in the table or None; value; end of the value's data without children)
	///
	/// значение по смещению: (ключ — индекс в таблице или None, значение, конец данных значения без детей)
	fn value(&mut self, at: usize) -> Result<(Option<usize>, V), String> {
		self.depth += 1;
		if self.depth > 512 {
			return Err(tr("слишком глубокая вложенность", "nesting too deep").into());
		}
		let t = *self.d.get(at).ok_or(tr("выход за конец файла", "past the end of the file"))?;
		if t & !0x1f != 0 || t & 0x0f > 6 {
			return Err(lformat!("неизвестный тип {t:#x} ({at:#x})", "unknown type {t:#x} ({at:#x})"));
		}
		let mut p = at + 1;
		let key = if t & 0x10 == 0 {
			let ko = self.u32(p)?;
			p += 4;
			Some(*self.keys.get(&ko).ok_or_else(|| lformat!("ключ по смещению {ko:#x} не найден", "key at offset {ko:#x} not found"))?)
		} else {
			None
		};
		let v = match t & 0x0f {
			0 => V::Null,
			6 => V::Bool(*self.d.get(p).ok_or(tr("выход за конец файла", "past the end of the file"))?),
			2 => V::Str(self.cstr(p)?.0),
			3 => V::Num(f64::from_le_bytes(self.d.get(p..p + 8).ok_or(tr("выход за конец файла", "past the end of the file"))?.try_into().unwrap())),
			4 | 5 => {
				let n = self.u32(p)? as usize;
				if n > self.d.len() / 4 {
					return Err(tr("повреждённое число членов", "damaged member count").into());
				}
				let mut offs = Vec::with_capacity(n);
				for i in 0..n {
					offs.push(self.u32(p + 4 + i * 4)? as usize);
				}
				let mut order: Vec<usize> = offs.clone();
				order.sort_unstable();
				let mut kids = Vec::with_capacity(n);
				for o in order {
					kids.push(self.value(o)?);
				}
				if t & 0x0f == 4 {
					let mut m = Vec::with_capacity(n);
					for (k, v) in kids {
						let k = k.ok_or(tr("член объекта без ключа", "object member without a key"))?;
						m.push((self.names[k].0.clone(), v));
					}
					V::Obj(m)
				} else {
					if kids.iter().any(|k| k.0.is_some()) {
						return Err(tr("элемент массива с ключом", "array element with a key").into());
					}
					V::Arr(kids.into_iter().map(|k| k.1).collect())
				}
			}
			_ => return Err(lformat!("тип {t:#x} не поддерживается ({at:#x})", "type {t:#x} is not supported ({at:#x})")),
		};
		self.depth -= 1;
		Ok((key, v))
	}
}

fn read_bin(d: &[u8]) -> Result<(V, Vec<(String, u32)>), String> {
	if !is_bjson(d) {
		return Err(tr("это не двоичный JSON", "this is not binary JSON").into());
	}
	let root = u64::from_le_bytes(d[8..16].try_into().unwrap()) as usize;
	if root > d.len() || root < 0x10 {
		return Err(tr("повреждённый заголовок", "damaged header").into());
	}
	let mut rd = Rd { d, keys: Default::default(), names: Vec::new(), depth: 0 };
	let mut p = 0x10;
	while p < root {
		let h = rd.u32(p)?;
		let (name, next) = rd.cstr(p + 4)?;
		rd.keys.insert(p as u32, rd.names.len());
		rd.names.push((name, h));
		p = next;
	}
	if p != root {
		return Err(tr("таблица ключей не сходится с заголовком", "the key table does not match the header").into());
	}
	let (k, v) = rd.value(root)?;
	if k != Some(0) && k.is_some() {
		return Err(tr("у корня непустой ключ", "the root has a non-empty key").into());
	}
	Ok((v, rd.names))
}

fn write_bin(v: &V, keys: &[(String, u32)], root_key: bool) -> Result<Vec<u8>, String> {
	let mut out = Vec::new();
	out.extend_from_slice(b"JSON\0\0\0\0\0\0\0\0\0\0\0\0");
	let mut kmap: std::collections::HashMap<&str, (u32, u32)> = Default::default();
	for (name, h) in keys {
		let at = out.len() as u32;
		out.extend_from_slice(&h.to_le_bytes());
		out.extend_from_slice(name.as_bytes());
		out.push(0);
		kmap.entry(name.as_str()).or_insert((at, *h));
	}
	let root = out.len() as u64;
	out[8..16].copy_from_slice(&root.to_le_bytes());
	let key = if root_key { Some("") } else { None };
	put(&mut out, v, key, &kmap)?;
	Ok(out)
}

fn put(out: &mut Vec<u8>, v: &V, key: Option<&str>, kmap: &std::collections::HashMap<&str, (u32, u32)>) -> Result<(), String> {
	let t: u8 = match v {
		V::Null => 0,
		V::Str(_) => 2,
		V::Num(_) => 3,
		V::Obj(_) => 4,
		V::Arr(_) => 5,
		V::Bool(_) => 6,
	};
	match key {
		Some(k) => {
			let (at, _) = kmap.get(k).ok_or_else(|| lformat!("ключа «{k}» нет в списке \"keys\" — новые ключи добавлять нельзя", "key \"{k}\" is not in the \"keys\" list: new keys cannot be added"))?;
			out.push(t);
			out.extend_from_slice(&at.to_le_bytes());
		}
		None => out.push(t | 0x10),
	}
	match v {
		V::Null => {}
		V::Bool(b) => out.push(*b),
		V::Str(s) => {
			if s.contains('\0') {
				return Err(tr("в строке символ \\u0000", "the string contains the character \\u0000").into());
			}
			out.extend_from_slice(s.as_bytes());
			out.push(0);
		}
		V::Num(n) => out.extend_from_slice(&n.to_le_bytes()),
		V::Obj(m) => {
			let table = out.len() + 4;
			out.extend_from_slice(&(m.len() as u32).to_le_bytes());
			out.resize(table + m.len() * 4, 0);
			let mut at = Vec::with_capacity(m.len());
			for (k, x) in m {
				at.push((kmap.get(k.as_str()).map(|x| x.1).unwrap_or(0), out.len() as u32));
				put(out, x, Some(k), kmap)?;
			}
			at.sort_by_key(|x| x.0);
			for (i, (_, o)) in at.iter().enumerate() {
				out[table + i * 4..table + i * 4 + 4].copy_from_slice(&o.to_le_bytes());
			}
		}
		V::Arr(a) => {
			let table = out.len() + 4;
			out.extend_from_slice(&(a.len() as u32).to_le_bytes());
			out.resize(table + a.len() * 4, 0);
			for (i, x) in a.iter().enumerate() {
				let o = out.len() as u32;
				out[table + i * 4..table + i * 4 + 4].copy_from_slice(&o.to_le_bytes());
				put(out, x, None, kmap)?;
			}
		}
	}
	Ok(())
}

fn esc(s: &str, out: &mut String) {
	out.push('"');
	for c in s.chars() {
		match c {
			'"' => out.push_str("\\\""),
			'\\' => out.push_str("\\\\"),
			'\n' => out.push_str("\\n"),
			'\r' => out.push_str("\\r"),
			'\t' => out.push_str("\\t"),
			c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
			c => out.push(c),
		}
	}
	out.push('"');
}

fn num(n: f64) -> Result<String, String> {
	if !n.is_finite() {
		return Err(tr("число не конечное (NaN/∞)", "the number is not finite (NaN/∞)").into());
	}
	Ok(format!("{n}"))
}

/// simple values and short arrays of numbers go on one line
///
/// простые значения и короткие массивы чисел — в одну строку
fn flat(v: &V) -> bool {
	match v {
		V::Arr(a) => a.len() <= 16 && a.iter().all(|x| matches!(x, V::Num(_) | V::Bool(_) | V::Null)),
		V::Obj(_) => false,
		_ => true,
	}
}

fn print(v: &V, ind: usize, out: &mut String) -> Result<(), String> {
	let pad = |n: usize| "\t".repeat(n);
	match v {
		V::Null => out.push_str("null"),
		V::Bool(0) => out.push_str("false"),
		V::Bool(1) => out.push_str("true"),
		V::Bool(b) => return Err(lformat!("bool со значением {b}", "bool with the value {b}")),
		V::Str(s) => esc(s, out),
		V::Num(n) => out.push_str(&num(*n)?),
		V::Arr(a) if flat(v) => {
			out.push('[');
			for (i, x) in a.iter().enumerate() {
				if i > 0 {
					out.push_str(", ");
				}
				print(x, ind, out)?;
			}
			out.push(']');
		}
		V::Arr(a) => {
			out.push_str("[\n");
			for (i, x) in a.iter().enumerate() {
				out.push_str(&pad(ind + 1));
				print(x, ind + 1, out)?;
				out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
			}
			out.push_str(&pad(ind));
			out.push(']');
		}
		V::Obj(m) => {
			if m.is_empty() {
				out.push_str("{}");
				return Ok(());
			}
			out.push_str("{\n");
			for (i, (k, x)) in m.iter().enumerate() {
				out.push_str(&pad(ind + 1));
				esc(k, out);
				out.push_str(": ");
				print(x, ind + 1, out)?;
				out.push_str(if i + 1 < m.len() { ",\n" } else { "\n" });
			}
			out.push_str(&pad(ind));
			out.push('}');
		}
	}
	Ok(())
}

struct Ps<'a> {
	s: &'a [u8],
	p: usize,
}

impl Ps<'_> {
	fn ws(&mut self) {
		while self.p < self.s.len() && matches!(self.s[self.p], b' ' | b'\t' | b'\r' | b'\n') {
			self.p += 1;
		}
	}
	fn err(&self, what: &str) -> String {
		let line = self.s[..self.p.min(self.s.len())].iter().filter(|&&b| b == b'\n').count() + 1;
		lformat!("строка {line}: {what}", "line {line}: {what}")
	}
	fn eat(&mut self, c: u8) -> Result<(), String> {
		self.ws();
		if self.s.get(self.p) == Some(&c) {
			self.p += 1;
			Ok(())
		} else {
			Err(self.err(&lformat!("ожидался «{}»", "expected \"{}\"", c as char)))
		}
	}
	fn string(&mut self) -> Result<String, String> {
		self.eat(b'"')?;
		let mut out = String::new();
		loop {
			let start = self.p;
			while self.p < self.s.len() && self.s[self.p] != b'"' && self.s[self.p] != b'\\' {
				self.p += 1;
			}
			out.push_str(std::str::from_utf8(&self.s[start..self.p]).map_err(|_| self.err(tr("строка не UTF-8", "string is not UTF-8")))?);
			match self.s.get(self.p) {
				Some(b'"') => {
					self.p += 1;
					return Ok(out);
				}
				Some(b'\\') => {
					let c = *self.s.get(self.p + 1).ok_or_else(|| self.err(tr("строка без конца", "unterminated string")))?;
					self.p += 2;
					match c {
						b'"' => out.push('"'),
						b'\\' => out.push('\\'),
						b'/' => out.push('/'),
						b'b' => out.push('\u{8}'),
						b'f' => out.push('\u{c}'),
						b'n' => out.push('\n'),
						b'r' => out.push('\r'),
						b't' => out.push('\t'),
						b'u' => {
							let hex = |ps: &mut Ps| -> Result<u32, String> {
								let h = ps.s.get(ps.p..ps.p + 4).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(|| ps.err(tr("плохой \\u", "bad \\u")))?;
								ps.p += 4;
								Ok(h)
							};
							let mut u = hex(self)?;
							if (0xD800..0xDC00).contains(&u) && self.s.get(self.p..self.p + 2) == Some(b"\\u") {
								self.p += 2;
								let lo = hex(self)?;
								u = 0x10000 + ((u - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3ff);
							}
							out.push(char::from_u32(u).ok_or_else(|| self.err(tr("плохой \\u", "bad \\u")))?);
						}
						_ => return Err(self.err(tr("неизвестная последовательность \\", "unknown escape sequence \\"))),
					}
				}
				_ => return Err(self.err(tr("строка без конца", "unterminated string"))),
			}
		}
	}
	fn value(&mut self) -> Result<V, String> {
		self.ws();
		match self.s.get(self.p) {
			Some(b'{') => {
				self.p += 1;
				self.ws();
				if self.s.get(self.p) == Some(&b'}') {
					self.p += 1;
					return Ok(V::Obj(Vec::new()));
				}
				let mut m = Vec::new();
				loop {
					let k = self.string()?;
					self.eat(b':')?;
					let v = self.value()?;
					m.push((k, v));
					self.ws();
					match self.s.get(self.p) {
						Some(b',') => self.p += 1,
						Some(b'}') => {
							self.p += 1;
							break;
						}
						_ => return Err(self.err(tr("ожидалась «,» или «}»", "expected \",\" or \"}\""))),
					}
				}
				Ok(V::Obj(m))
			}
			Some(b'[') => {
				self.p += 1;
				self.ws();
				if self.s.get(self.p) == Some(&b']') {
					self.p += 1;
					return Ok(V::Arr(Vec::new()));
				}
				let mut a = Vec::new();
				loop {
					a.push(self.value()?);
					self.ws();
					match self.s.get(self.p) {
						Some(b',') => self.p += 1,
						Some(b']') => {
							self.p += 1;
							break;
						}
						_ => return Err(self.err(tr("ожидалась «,» или «]»", "expected \",\" or \"]\""))),
					}
				}
				Ok(V::Arr(a))
			}
			Some(b'"') => Ok(V::Str(self.string()?)),
			Some(b't') if self.s[self.p..].starts_with(b"true") => {
				self.p += 4;
				Ok(V::Bool(1))
			}
			Some(b'f') if self.s[self.p..].starts_with(b"false") => {
				self.p += 5;
				Ok(V::Bool(0))
			}
			Some(b'n') if self.s[self.p..].starts_with(b"null") => {
				self.p += 4;
				Ok(V::Null)
			}
			Some(c) if *c == b'-' || c.is_ascii_digit() => {
				let start = self.p;
				while self.p < self.s.len() && matches!(self.s[self.p], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
					self.p += 1;
				}
				let t = std::str::from_utf8(&self.s[start..self.p]).unwrap();
				t.parse::<f64>().map(V::Num).map_err(|_| self.err(&lformat!("плохое число {t}", "bad number {t}")))
			}
			_ => Err(self.err(tr("ожидалось значение", "expected a value"))),
		}
	}
}

/// binary JSON -> text; checked: the text builds into the same file byte for byte
///
/// двоичный JSON -> текст; с проверкой: текст собирается в тот же файл байт в байт
pub fn decompile(d: &[u8]) -> Result<String, String> {
	let (v, keys) = read_bin(d)?;
	let root_key = d.get(u64::from_le_bytes(d[8..16].try_into().unwrap()) as usize).is_some_and(|t| t & 0x10 == 0);
	let mut out = String::from("{\n\t\"kiseki\": \"liberl-bjson\",\n");
	if !root_key {
		out.push_str("\t\"root-key\": false,\n");
	}
	out.push_str("\t\"data\": ");
	print(&v, 1, &mut out)?;
	out.push_str(",\n\t\"keys\": [\n");
	for (i, (k, h)) in keys.iter().enumerate() {
		out.push_str("\t\t[");
		esc(k, &mut out);
		out.push_str(&format!(", {h}]"));
		out.push_str(if i + 1 < keys.len() { ",\n" } else { "\n" });
	}
	out.push_str("\t]\n}\n");
	let back = compile(&out).map_err(|e| lformat!("самопроверка: {e}", "self-check: {e}"))?;
	if back != d {
		let at = back.iter().zip(d).position(|(a, b)| a != b).unwrap_or(back.len().min(d.len()));
		return Err(lformat!("самопроверка: собирается иначе (с {at:#x}, размер {} вместо {})", "self-check: builds differently (from {at:#x}, size {} instead of {})", back.len(), d.len()));
	}
	Ok(out)
}

pub fn looks_like(src: &str) -> bool {
	let s = src.trim_start_matches('\u{FEFF}').trim_start();
	s.starts_with('{') && s.contains("\"liberl-bjson\"")
}

/// text -> binary JSON
///
/// текст -> двоичный JSON
pub fn compile(text: &str) -> Result<Vec<u8>, String> {
	let text = text.trim_start_matches('\u{FEFF}');
	let mut ps = Ps { s: text.as_bytes(), p: 0 };
	let top = ps.value()?;
	let V::Obj(m) = top else { return Err(tr("ожидался объект { \"kiseki\": … }", "expected an object { \"kiseki\": … }").into()) };
	let get = |k: &str| m.iter().find(|x| x.0 == k).map(|x| &x.1);
	if get("kiseki") != Some(&V::Str(MAGIC.into())) {
		return Err(lformat!("это не файл {MAGIC}", "this is not a {MAGIC} file"));
	}
	let data = get("data").ok_or(tr("нет \"data\"", "no \"data\""))?;
	let root_key = get("root-key") != Some(&V::Bool(0));
	let mut keys = Vec::new();
	match get("keys") {
		Some(V::Arr(a)) => {
			for k in a {
				match k {
					V::Arr(p) if p.len() == 2 => match (&p[0], &p[1]) {
						(V::Str(n), V::Num(h)) if *h >= 0.0 && *h <= u32::MAX as f64 && h.fract() == 0.0 => keys.push((n.clone(), *h as u32)),
						_ => return Err(tr("\"keys\": ожидалось [\"имя\", хеш]", "\"keys\": expected [\"name\", hash]").into()),
					},
					_ => return Err(tr("\"keys\": ожидалось [\"имя\", хеш]", "\"keys\": expected [\"name\", hash]").into()),
				}
			}
		}
		_ => return Err(tr("нет \"keys\"", "no \"keys\"").into()),
	}
	write_bin(data, &keys, root_key)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn small_roundtrip() {
		let text = "{\"kiseki\": \"liberl-bjson\", \"data\": {\"a\": 1, \"b\": [true, \"x\"]}, \"keys\": [[\"\", 4294967295], [\"a\", 2], [\"b\", 1]]}";
		let bin = compile(text).unwrap();
		assert!(is_bjson(&bin));
		let back = decompile(&bin).unwrap();
		assert_eq!(compile(&back).unwrap(), bin);
		assert!(back.contains("\"a\": 1") && back.contains("true") && back.contains("\"x\""));
	}
}
