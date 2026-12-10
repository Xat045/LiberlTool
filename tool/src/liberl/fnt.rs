#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
use serde_json::Value;

const HEAD: usize = 0x28;
const REC: usize = 24;
const FIELDS: [&str; 10] = ["Код", "Страница", "X", "Y", "Ширина", "Высота", "Канал", "Сдвиг X", "Сдвиг Y", "Шаг"];

fn u16_at(d: &[u8], o: usize) -> u16 {
	u16::from_le_bytes([d[o], d[o + 1]])
}
fn u32_at(d: &[u8], o: usize) -> u32 {
	u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

pub fn is_fnt(d: &[u8]) -> bool {
	d.len() >= HEAD && &d[..4] == b"FCV\0" && &d[0x20..0x24] == b"FLTI"
}

pub fn looks_like(src: &str) -> bool {
	let t = src.trim_start_matches('\u{FEFF}').trim_start();
	t.starts_with('{') && t.contains("\"Шрифт\": \"FCV\"")
}

pub fn decompile(d: &[u8]) -> Result<String, String> {
	if !is_fnt(d) {
		return Err(tr("не шрифт FCV", "not an FCV font").into());
	}
	let n = u32_at(d, 8) as usize;
	if d.len() != HEAD + n * REC || u32_at(d, 0x24) as usize != n * REC {
		return Err(lformat!("шрифт устроен иначе: букв {n}, размер файла {}", "the font is laid out differently: {n} letters, file size {}", d.len()));
	}
	let mut s = String::from("{\n\t\"Шрифт\": \"FCV\",\n");
	s.push_str("\t\"Пояснение\": \"Одна строка — одна буква. «Буква» — только для чтения, важен «Код». X, Y, Ширина, Высота — место в атласе font_*.dds; Канал 256 — G, 512 — R; Шаг — ширина буквы в строке.\",\n");
	s.push_str(&format!("\t\"Заголовок\": \"{}\",\n\t\"Буквы\": [\n", hex(&d[4..8]) + &hex(&d[0x0C..0x20])));
	for i in 0..n {
		let o = HEAD + i * REC;
		let code = u32_at(d, o);
		let ch = char::from_u32(code).filter(|c| !c.is_control()).map(|c| c.to_string()).unwrap_or_default();
		let v = [code as i64, u32_at(d, o + 4) as i64, u16_at(d, o + 8) as i64, u16_at(d, o + 10) as i64, u16_at(d, o + 12) as i64, u16_at(d, o + 14) as i64, u16_at(d, o + 16) as i16 as i64, u16_at(d, o + 18) as i16 as i64, u16_at(d, o + 20) as i16 as i64, u16_at(d, o + 22) as i16 as i64];
		let mut line = format!("\t\t{{\"Буква\": {}", serde_json::to_string(&ch).unwrap_or_default());
		for (f, x) in FIELDS.iter().zip(v) {
			line.push_str(&format!(", \"{f}\": {x}"));
		}
		line.push('}');
		if i + 1 < n {
			line.push(',');
		}
		s.push_str(&line);
		s.push('\n');
	}
	s.push_str("\t]\n}\n");
	if compile(s.as_bytes())? != d {
		return Err(tr("внутренняя ошибка: после обратной сборки шрифт отличается от исходного", "internal error: after building back the font differs from the original").into());
	}
	Ok(s)
}

pub fn compile(json: &[u8]) -> Result<Vec<u8>, String> {
	let v: Value = serde_json::from_slice(json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(json)).map_err(|e| lformat!("ошибка JSON: {e}", "JSON error: {e}"))?;
	let head = unhex(v.get("Заголовок").and_then(|h| h.as_str()).ok_or(tr("нет «Заголовок»", "no header"))?).filter(|h| h.len() == 4 + 0x14).ok_or(tr("«Заголовок» повреждён", "the header is damaged"))?;
	let list = v.get("Буквы").and_then(|b| b.as_array()).ok_or(tr("нет «Буквы»", "no letters list"))?;
	let mut out = Vec::with_capacity(HEAD + list.len() * REC);
	out.extend_from_slice(b"FCV\0");
	out.extend_from_slice(&head[..4]);
	out.extend_from_slice(&(list.len() as u32).to_le_bytes());
	out.extend_from_slice(&head[4..]);
	out.extend_from_slice(b"FLTI");
	out.extend_from_slice(&((list.len() * REC) as u32).to_le_bytes());
	for (i, g) in list.iter().enumerate() {
		let num = |f: &str| g.get(f).and_then(|x| x.as_i64()).ok_or_else(|| lformat!("буква {}: нет числа «{f}»", "letter {}: no number in field {f}", i + 1));
		let code = num("Код")?;
		out.extend_from_slice(&(code as u32).to_le_bytes());
		out.extend_from_slice(&(num("Страница")? as u32).to_le_bytes());
		for f in &FIELDS[2..] {
			let x = num(f)?;
			if !(-32768..=65535).contains(&x) {
				return Err(lformat!("буква {}: «{f}» = {x} — вне 16 бит", "letter {}: field {f} = {x} does not fit in 16 bits", i + 1));
			}
			out.extend_from_slice(&(x as u16).to_le_bytes());
		}
	}
	Ok(out)
}

pub fn add_ttf(json: &[u8], atlas: &[u8], ttf: &[u8], chars: &str) -> Result<(String, Vec<u8>, usize), String> {
	let json = if is_fnt(json) { decompile(json)?.into_bytes() } else { json.to_vec() };
	let mut v: Value = serde_json::from_slice(json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&json)).map_err(|e| lformat!("ошибка JSON: {e}", "JSON error: {e}"))?;
	let mut img = image::load_from_memory(atlas).map_err(|e| lformat!("атлас не читается: {e}", "the atlas cannot be read: {e}"))?.to_rgba8();
	let list = v.get_mut("Буквы").and_then(|b| b.as_array_mut()).ok_or(tr("нет «Буквы»", "no letters list"))?;
	let num = |g: &Value, f: &str| g.get(f).and_then(|x| x.as_i64()).unwrap_or(0);
	let h = list.iter().find(|g| num(g, "Код") == 'H' as i64).ok_or(tr("в шрифте нет буквы H — не по чему подобрать размер", "the font has no letter H: nothing to match the size by"))?;
	let (cap, base, page) = ((num(h, "Высота") - 2) as f32, num(h, "Сдвиг Y") + num(h, "Высота") - 1, num(h, "Страница"));
	let want = crate::ttf_glyphs::chars_of(ttf, chars)?;
	if want.is_empty() {
		return Err(tr("в .ttf нет ни одной нужной буквы", "the .ttf has none of the needed letters").into());
	}
	let rs = crate::ttf_glyphs::rasterize(ttf, &want, cap)?;
	let codes: std::collections::HashSet<i64> = rs.iter().map(|r| r.code as i64).collect();
	list.retain(|g| !codes.contains(&num(g, "Код")));
	let (aw, ah) = (img.width() as i64, img.height() as i64);
	let free_y = |ch: i64| list.iter().filter(|g| num(g, "Канал") == ch).map(|g| num(g, "Y") + num(g, "Высота")).max().unwrap_or(0) + 2;
	let mut shelves = [(256i64, free_y(256)), (512, free_y(512))].into_iter();
	let (mut ch, mut y) = shelves.next().unwrap_or((256, 0));
	let (mut x, mut row) = (0i64, 0i64);
	for r in &rs {
		let (w, hh) = (r.w.max(1) as i64 + 2, r.h.max(1) as i64 + 2);
		if x + w > aw {
			(x, y, row) = (0, y + row + 1, 0);
		}
		if y + hh > ah {
			let Some((c, yy)) = shelves.next() else {
				return Err(tr("в атласе не хватает места для новых букв", "the atlas has no room for the new letters").into());
			};
			(ch, x, y, row) = (c, 0, yy, 0);
			if y + hh > ah {
				return Err(tr("в атласе не хватает места для новых букв", "the atlas has no room for the new letters").into());
			}
		}
		let k = if ch == 256 { 1 } else { 0 };
		for yy in 0..hh {
			for xx in 0..w {
				img.get_pixel_mut((x + xx) as u32, (y + yy) as u32).0[k] = 0;
			}
		}
		for yy in 0..r.h as i64 {
			for xx in 0..r.w as i64 {
				img.get_pixel_mut((x + 1 + xx) as u32, (y + 1 + yy) as u32).0[k] = r.cov[(yy * r.w as i64 + xx) as usize];
			}
		}
		let c = char::from_u32(r.code).map(String::from).unwrap_or_default();
		list.push(serde_json::json!({
			"Буква": c, "Код": r.code, "Страница": page, "X": x, "Y": y, "Ширина": w, "Высота": hh, "Канал": ch,
			"Сдвиг X": r.left as i64 - 1, "Сдвиг Y": base + r.top as i64 - 1, "Шаг": r.adv,
		}));
		x += w + 1;
		row = row.max(hh);
	}
	list.sort_by_key(|g| num(g, "Код"));
	let fnt = compile(serde_json::to_string(&v).map_err(|e| e.to_string())?.as_bytes())?;
	let mut png = Vec::new();
	image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageOutputFormat::Png).map_err(|e| e.to_string())?;
	Ok((decompile(&fnt)?, png, rs.len()))
}

pub fn ttf_files(font: &std::path::Path, atlas: &std::path::Path, ttf: &std::path::Path, chars: &str) -> Result<(std::path::PathBuf, std::path::PathBuf, usize), String> {
	let rd = |p: &std::path::Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
	let wr = |p: &std::path::Path, d: &[u8]| std::fs::write(p, d).map_err(|e| format!("{}: {e}", p.display()));
	let (json, png, n) = add_ttf(&rd(font)?, &rd(atlas)?, &rd(ttf)?, chars)?;
	let stem = font.file_stem().unwrap_or_default().to_string_lossy().into_owned();
	let out = font.with_file_name(format!("{stem}_ttf.json"));
	wr(&out, json.as_bytes())?;
	wr(&out.with_extension("fnt"), &compile(json.as_bytes())?)?;
	let png_out = atlas.with_file_name(format!("{}_ttf.png", atlas.file_stem().unwrap_or_default().to_string_lossy()));
	wr(&png_out, &png)?;
	Ok((out, png_out, n))
}

fn hex(b: &[u8]) -> String {
	b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
	if !s.len().is_multiple_of(2) {
		return None;
	}
	(0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}
