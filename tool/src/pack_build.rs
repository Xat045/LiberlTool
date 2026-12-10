#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
use crate::pack::{HEAD, MAGIC, file_nonce, sum, xor};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const CODER: &str = "webp9";

struct Item {
	sub: String,
	name: String,
	path: PathBuf,
}

fn collect(dir: &Path) -> Result<Vec<Item>, String> {
	fn walk(d: &Path, pre: &str, sub: &str, out: &mut Vec<Item>) -> std::io::Result<()> {
		let mut v: Vec<_> = std::fs::read_dir(d)?.collect::<Result<_, _>>()?;
		v.sort_by_key(|e| e.file_name());
		for e in v {
			let n = e.file_name().to_string_lossy().to_string();
			if !e.file_type()?.is_dir() {
				out.push(Item { sub: sub.into(), name: format!("{pre}{n}"), path: e.path() });
			} else if pre.is_empty() && sub.is_empty() && n.ends_with(".dat") {
				walk(&e.path(), "", &n, out)?;
			} else {
				walk(&e.path(), &format!("{pre}{n}/"), sub, out)?;
			}
		}
		Ok(())
	}
	let mut v = Vec::new();
	walk(dir, "", "", &mut v).map_err(|e| format!("{}: {e}", dir.display()))?;
	Ok(v)
}

pub fn build(dir: &Path, out: &Path) -> Result<usize, String> {
	let items = collect(dir)?;
	let cache = std::env::var("KISEKI_PACK_CACHE").ok().filter(|s| !s.is_empty()).map(PathBuf::from);
	if let Some(c) = &cache {
		std::fs::create_dir_all(c).map_err(|e| format!("{}: {e}", c.display()))?;
	}
	let files: Vec<Mutex<Result<Vec<u8>, String>>> = items.iter().map(|_| Mutex::new(Err(String::new()))).collect();
	let next = AtomicUsize::new(0);
	std::thread::scope(|s| {
		for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()).min(items.len().max(1)) {
			s.spawn(|| {
				loop {
					let k = next.fetch_add(1, Ordering::Relaxed);
					let Some(it) = items.get(k) else { break };
					*files[k].lock().unwrap() = load(it, cache.as_deref());
				}
			});
		}
	});
	let mut done = Vec::new();
	for (it, f) in items.iter().zip(files) {
		done.push((it, f.into_inner().unwrap()?));
	}
	let mut subs: Vec<&str> = items.iter().map(|i| i.sub.as_str()).filter(|s| !s.is_empty()).collect();
	subs.dedup();
	let nested: Vec<(String, Vec<u8>)> = subs.iter().map(|&s| (s.to_string(), image(done.iter().filter(|d| d.0.sub == s).map(|d| (d.0.name.as_str(), &d.1[..], false))))).collect();
	let raw = image(done.iter().filter(|d| d.0.sub.is_empty()).map(|d| (d.0.name.as_str(), &d.1[..], false)).chain(nested.iter().map(|n| (n.0.as_str(), &n.1[..], true))));
	std::fs::write(out, raw).map_err(|e| format!("{}: {e}", out.display()))?;
	Ok(items.len())
}

fn image<'a>(files: impl Iterator<Item = (&'a str, &'a [u8], bool)>) -> Vec<u8> {
	let files: Vec<_> = files.map(|(n, b, sub)| (n, b, sub, sum(b))).collect();
	let mut id = Vec::new();
	for (n, _, _, s) in &files {
		id.extend(n.as_bytes());
		id.extend(s.to_le_bytes());
	}
	let nonce = xxhash_rust::xxh64::xxh64(&id, 0x5EED);
	let (mut toc, mut data) = ((files.len() as u32).to_le_bytes().to_vec(), Vec::new());
	for (n, b, sub, s) in &files {
		toc.push(u8::from(*sub));
		toc.extend((n.len() as u16).to_le_bytes());
		toc.extend(n.as_bytes());
		toc.extend((data.len() as u64).to_le_bytes());
		toc.extend((b.len() as u32).to_le_bytes());
		toc.extend(s.to_le_bytes());
		let at = data.len();
		data.extend_from_slice(b);
		if !sub {
			xor(&mut data[at..], file_nonce(nonce, *s));
		}
	}
	let mut out = MAGIC.to_vec();
	out.extend(nonce.to_le_bytes());
	out.extend((toc.len() as u32).to_le_bytes());
	out.extend(sum(&toc).to_le_bytes());
	debug_assert_eq!(out.len(), HEAD);
	xor(&mut toc, nonce);
	out.extend(toc);
	out.extend(data);
	out
}

fn load(it: &Item, cache: Option<&Path>) -> Result<Vec<u8>, String> {
	let data = std::fs::read(&it.path).map_err(|e| format!("{}: {e}", it.path.display()))?;
	if !it.name.to_lowercase().ends_with(".png") {
		return Ok(data);
	}
	let spare = cache.map(|c| c.join(format!("{:016x}{:016x}.{CODER}", sum(&data), xxhash_rust::xxh64::xxh64(&data, 1))));
	if let Some(w) = spare.as_ref().and_then(|p| std::fs::read(p).ok()).filter(|b| b.len() >= 8 && b[..8] == sum(&b[8..]).to_le_bytes()) {
		return Ok(if w.len() == 8 { data } else { w[8..].to_vec() });
	}
	let webp = match png_to_webp(&data) {
		Ok(w) => w,
		Err(e) => {
			leprintln!("{}: оставлен PNG ({e})", "{}: kept as PNG ({e})", it.name);
			return Ok(data);
		}
	};
	if let Some(p) = spare {
		let body = webp.as_deref().unwrap_or(&[]);
		let mut b = sum(body).to_le_bytes().to_vec();
		b.extend(body);
		let tmp = p.with_extension(format!("tmp{}", std::process::id()));
		if std::fs::write(&tmp, b).is_ok() {
			let _ = std::fs::rename(&tmp, &p);
		}
	}
	Ok(webp.unwrap_or(data))
}

pub fn png_to_webp(png: &[u8]) -> Result<Option<Vec<u8>>, String> {
	let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).map_err(|e| lformat!("не удалось прочитать PNG: {e}", "could not read the PNG: {e}"))?.to_rgba8();
	let webp = webp_lossless(&img)?;
	Ok((webp.len() < png.len()).then_some(webp))
}

pub fn webp_lossless(img: &image::RgbaImage) -> Result<Vec<u8>, String> {
	let (w, h) = img.dimensions();
	let webp = unsafe {
		use libwebp_sys as s;
		let mut cfg: s::WebPConfig = std::mem::zeroed();
		if !s::WebPInitConfig(&mut cfg) || s::WebPConfigLosslessPreset(&mut cfg, 9) == 0 {
			return Err(tr("WebP: не удалось настроить кодировщик", "WebP: could not set up the encoder").into());
		}
		cfg.exact = 1;
		let mut pic: s::WebPPicture = std::mem::zeroed();
		if !s::WebPPictureInit(&mut pic) {
			return Err(tr("WebP: не удалось создать картинку", "WebP: could not create the image").into());
		}
		pic.use_argb = 1;
		pic.width = w as i32;
		pic.height = h as i32;
		if s::WebPPictureImportRGBA(&mut pic, img.as_raw().as_ptr(), (w * 4) as i32) == 0 {
			s::WebPPictureFree(&mut pic);
			return Err(tr("WebP: не удалось передать точки", "WebP: could not pass the pixels").into());
		}
		let mut wr: s::WebPMemoryWriter = std::mem::zeroed();
		s::WebPMemoryWriterInit(&mut wr);
		pic.writer = Some(s::WebPMemoryWrite);
		pic.custom_ptr = (&mut wr as *mut s::WebPMemoryWriter).cast();
		let ok = s::WebPEncode(&cfg, &mut pic);
		let out = if ok != 0 { std::slice::from_raw_parts(wr.mem, wr.size).to_vec() } else { Vec::new() };
		s::WebPMemoryWriterClear(&mut wr);
		s::WebPPictureFree(&mut pic);
		if ok == 0 {
			return Err(lformat!("WebP: ошибка кодирования {:?}", "WebP: encoding error {:?}", pic.error_code));
		}
		out
	};
	let back = image::load_from_memory_with_format(&webp, image::ImageFormat::WebP).map_err(|e| lformat!("WebP не читается: {e}", "the WebP cannot be read: {e}"))?.to_rgba8();
	if back.dimensions() != (w, h) || back.as_raw() != img.as_raw() {
		return Err(tr("WebP отличается от исходной картинки", "the WebP differs from the source image").into());
	}
	Ok(webp)
}
