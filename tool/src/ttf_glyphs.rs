#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};

#[derive(Clone, Debug)]
pub struct Raster {
	pub code: u32,
	pub w: u32,
	pub h: u32,
	pub left: i32,
	pub top: i32,
	pub adv: i32,
	pub cov: Vec<u8>,
}

const RU_MARKS: &str = "«»—–…№„“”";

pub fn chars_of(ttf: &[u8], spec: &str) -> Result<Vec<char>, String> {
	let f = FontRef::try_from_slice(ttf).map_err(|_| tr("не шрифт .ttf / .otf", "not a .ttf / .otf font").to_string())?;
	let has = |c: char| f.glyph_id(c).0 != 0;
	let mut v: Vec<char> = match spec.trim() {
		"" | "ru" => (0x400..=0x45F).filter_map(char::from_u32).chain(RU_MARKS.chars()).collect(),
		"all" => f.codepoint_ids().map(|(_, c)| c).collect(),
		s => s.chars().filter(|c| !c.is_whitespace() || *c == ' ').collect(),
	};
	v.retain(|&c| has(c));
	v.sort_unstable();
	v.dedup();
	Ok(v)
}

pub fn rasterize(ttf: &[u8], chars: &[char], cap_px: f32) -> Result<Vec<Raster>, String> {
	let f = FontRef::try_from_slice(ttf).map_err(|_| tr("не шрифт .ttf / .otf", "not a .ttf / .otf font").to_string())?;
	let cap_units = ['H', 'Н']
		.iter()
		.find_map(|&c| {
			let id = f.glyph_id(c);
			(id.0 != 0).then(|| f.outline(id)).flatten().map(|o| (o.bounds.max.y - o.bounds.min.y).abs())
		})
		.filter(|h| *h > 0.0)
		.ok_or(tr("в шрифте нет буквы H или Н — не по чему подобрать размер", "the font has no letter H: nothing to match the size by"))?;
	if cap_px < 1.0 {
		return Err(lformat!("размер заглавной {cap_px} — слишком мал", "capital letter size {cap_px} is too small"));
	}
	let scale = PxScale::from(f.height_unscaled() * cap_px / cap_units);
	let sf = f.as_scaled(scale);
	let mut out = Vec::new();
	for &c in chars {
		let id = f.glyph_id(c);
		if id.0 == 0 {
			continue;
		}
		let adv = sf.h_advance(id).round() as i32;
		let mut r = Raster { code: c as u32, w: 0, h: 0, left: 0, top: 0, adv, cov: Vec::new() };
		if let Some(og) = f.outline_glyph(id.with_scale_and_position(scale, point(0.0, 0.0))) {
			let b = og.px_bounds();
			let (w, h) = (b.width() as u32, b.height() as u32);
			let mut cov = vec![0u8; (w * h) as usize];
			og.draw(|x, y, k| {
				if x < w && y < h {
					cov[(y * w + x) as usize] = (k.clamp(0.0, 1.0) * 255.0).round() as u8;
				}
			});
			r = Raster { w, h, left: b.min.x as i32, top: b.min.y as i32, cov, ..r };
		}
		out.push(r);
	}
	Ok(out)
}
