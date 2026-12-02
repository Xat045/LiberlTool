//! .pac archives (FPAC) of the Trails in the Sky remakes: no compression, an index by the CRC32 of the names;
//! reading and rebuilding. Trails in the Sky 2nd Chapter textures inside .pac are in an LZ4 frame.
//!
//! Архивы .pac (FPAC) ремейков Trails in the Sky: без сжатия, оглавление по CRC32 имён — чтение и пересборка.
//! Текстуры Trails in the Sky 2nd Chapter внутри .pac лежат в кадре LZ4.

#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
use std::path::Path;
use xxhash_rust::xxh64::xxh64;

/// Trails in the Sky 2nd Chapter: textures (.dds) in .pac are in an LZ4 frame (starting with 04 22 4D 18; independent
/// 4 MB blocks with the content size and checksum). Other files and all files of 1st Chapter are uncompressed.
///
/// Trails in the Sky 2nd Chapter: текстуры (.dds) в .pac лежат в кадре LZ4 (начало 04 22 4D 18; блоки по 4 МБ,
/// независимые, с размером и суммой содержимого). Остальные файлы и все файлы 1st — без сжатия.
pub fn is_lz4_frame(d: &[u8]) -> bool {
	d.starts_with(&[0x04, 0x22, 0x4D, 0x18])
}

pub fn lz4_unframe(d: &[u8]) -> Result<Vec<u8>, String> {
	let mut out = Vec::new();
	std::io::Read::read_to_end(&mut lz4_flex::frame::FrameDecoder::new(d), &mut out).map_err(|e| lformat!("кадр LZ4: {e}", "LZ4 frame: {e}"))?;
	Ok(out)
}

/// Compresses into an LZ4 frame with the same settings as the game.
///
/// Сжать в кадр LZ4 с теми же настройками, что у игры.
pub fn lz4_frame(d: &[u8]) -> Vec<u8> {
	use lz4_flex::frame::{BlockMode, BlockSize, FrameEncoder, FrameInfo};
	let info = FrameInfo::new().block_size(BlockSize::Max4MB).block_mode(BlockMode::Independent).content_checksum(true).content_size(Some(d.len() as u64));
	let mut w = FrameEncoder::with_frame_info(info, Vec::with_capacity(d.len() / 2));
	std::io::Write::write_all(&mut w, d).expect(tr("запись в память", "writing to memory"));
	w.finish().expect(tr("запись в память", "writing to memory"))
}

/// File in the archive: path inside the archive, size and data offset.
///
/// Файл в архиве: путь внутри архива, размер и смещение данных.
#[derive(Clone, Debug)]
pub struct Entry {
	pub name: String,
	pub size: u64,
	pub offset: u64,
}

impl Entry {
	/// Signature telling whether the file changed: .pac has no content hash, so the offset and size are used (a game update
	/// rebuilds the archive and the offsets change).
	///
	/// Подпись «изменился ли файл»: хеша содержимого в .pac нет — смещение и размер (при обновлении игры
	/// архив пересобирается и смещения меняются).
	pub fn sig(&self) -> String {
		format!("{:016x}-{}", self.offset, self.size)
	}
}

pub struct Archive {
	pub path: std::path::PathBuf,
	pub entries: Vec<Entry>,
	/// project folder for the files of this archive (the archive's path in the game without .pac: "pac/steam/script_en")
	///
	/// папка проекта для файлов этого архива (путь архива в игре без .pac: «pac/steam/script_en»)
	pub label: String,
}

fn u32at(d: &[u8], o: usize) -> Result<u32, String> {
	d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| tr("архив обрезан", "the archive is truncated").to_string())
}
fn u64at(d: &[u8], o: usize) -> Result<u64, String> {
	d.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| tr("архив обрезан", "the archive is truncated").to_string())
}

impl Archive {
	/// .pac: "FPAC", u32 file count, u32 data start, u32 1; 32-byte entries {u64 name hash, u64 name offset, u64 size,
	/// u64 data offset} sorted by hash; UTF-8 names with \0; uncompressed data.
	/// Reads only the index; file data is read on demand.
	///
	/// .pac: «FPAC», u32 число файлов, u32 начало данных, u32 1; записи по 32 байта {u64 хеш имени, u64 смещение имени,
	/// u64 размер, u64 смещение данных}, отсортированы по хешу; имена UTF-8 с \0; данные без сжатия.
	/// Читает только оглавление; данные файлов — по запросу.
	pub fn open(path: &Path) -> Result<Archive, String> {
		use std::io::Read;
		let err = |e: std::io::Error| format!("{}: {e}", path.display());
		let mut f = std::fs::File::open(path).map_err(err)?;
		let file_len = f.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
		let mut h = [0u8; 16];
		f.read_exact(&mut h).map_err(err)?;
		if !h.starts_with(b"FPAC") {
			return Err(lformat!("{}: это не архив .pac", "{}: this is not a .pac archive", path.display()));
		}
		let n = u32at(&h, 4)? as usize;
		let data_start = u32at(&h, 8)? as usize;
		if n > 10_000_000 || (16 + 32 * n) as u64 > file_len || data_start < 16 + 32 * n || data_start as u64 > file_len {
			return Err(lformat!("{}: повреждённое оглавление .pac", "{}: damaged .pac table of contents", path.display()));
		}
		let mut toc = vec![0u8; data_start - 16];
		f.read_exact(&mut toc).map_err(err)?;
		let mut entries = Vec::with_capacity(n);
		for k in 0..n {
			let r = &toc[k * 32..k * 32 + 32];
			let name_off = u64at(r, 8)? as usize;
			let size = u64at(r, 16)?;
			let offset = u64at(r, 24)?;
			let rel = name_off.checked_sub(16).filter(|&x| x < toc.len()).ok_or_else(|| lformat!("{}: имя записи {k} вне оглавления", "{}: entry name {k} is outside the table of contents", path.display()))?;
			let end = toc[rel..].iter().position(|&b| b == 0).map(|e| rel + e).unwrap_or(toc.len());
			entries.push(Entry { name: String::from_utf8_lossy(&toc[rel..end]).replace('\\', "/"), size, offset });
		}
		Ok(Archive { path: path.to_path_buf(), entries, label: String::new() })
	}

	pub fn read(&self, e: &Entry) -> Result<Vec<u8>, String> {
		use std::io::{Read, Seek, SeekFrom};
		let err = |x: std::io::Error| format!("{}: {x}", self.path.display());
		if e.size == 0 {
			return Ok(Vec::new());
		}
		let mut f = std::fs::File::open(&self.path).map_err(err)?;
		let file_len = f.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
		if e.offset.saturating_add(e.size) > file_len {
			return Err(lformat!("{}: запись выходит за конец архива (архив повреждён или обрезан)", "{}: an entry goes past the end of the archive (damaged or truncated)", e.name));
		}
		f.seek(SeekFrom::Start(e.offset)).map_err(err)?;
		let mut raw = vec![0u8; e.size as usize];
		f.read_exact(&mut raw).map_err(err)?;
		Ok(raw)
	}
}

/// A file already in the build's temporary file: only these numbers stay in memory.
///
/// Файл, уже лежащий во временном файле сборки: в памяти только эти числа.
#[derive(Clone, Copy, Debug)]
pub struct Spooled {
	offset: u64,
	size: u64,
	hash: u64,
}

/// Temporary build file: finished files are written into it so large archives are not kept in memory.
/// It deletes itself when no longer needed.
///
/// Временный файл сборки: сюда пишутся готовые файлы, чтобы большие архивы не держать в памяти.
/// Удаляется сам, когда больше не нужен.
pub struct Spool {
	path: std::path::PathBuf,
	file: std::sync::Mutex<(std::fs::File, u64)>,
}

impl Spool {
	pub fn create(path: &Path) -> Result<Spool, String> {
		let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
		Ok(Spool { path: path.to_path_buf(), file: std::sync::Mutex::new((f, 0)) })
	}

	/// Appends the data to the file (as it is: .pac stores files uncompressed). Can be called from several threads.
	///
	/// Дописать данные в файл (как есть: .pac хранит файлы без сжатия). Можно вызывать из нескольких потоков.
	pub fn put(&self, data: &[u8]) -> Result<Spooled, String> {
		use std::io::Write;
		let hash = xxh64(data, 0);
		let mut g = self.file.lock().unwrap();
		let offset = g.1;
		g.0.write_all(data).map_err(|e| format!("{}: {e}", self.path.display()))?;
		g.1 += data.len() as u64;
		Ok(Spooled { offset, size: data.len() as u64, hash })
	}
}

impl Drop for Spool {
	fn drop(&mut self) {
		let _ = std::fs::remove_file(&self.path);
	}
}

/// Verifies a written archive without loading it all into memory: files are read one by one and compared with the
/// checksum of the built ones. Ok holds how many files were checked.
///
/// Проверка записанного архива без загрузки всего в память: файлы читаются по одному
/// и сравниваются с контрольной суммой собранного. Ok — сколько файлов проверено.
pub fn verify_spooled<'a>(path: &Path, expect: impl IntoIterator<Item = (&'a str, Spooled)>) -> Result<usize, String> {
	let a = Archive::open(path)?;
	let by: std::collections::HashMap<String, &Entry> = a.entries.iter().map(|e| (e.name.to_lowercase().replace('\\', "/"), e)).collect();
	let mut n = 0;
	for (name, s) in expect {
		let e = by.get(&name.to_lowercase().replace('\\', "/")).ok_or_else(|| lformat!("{name}: нет в архиве", "{name}: not in the archive"))?;
		let d = a.read(e)?;
		if d.len() as u64 != s.size || xxh64(&d, 0) != s.hash {
			return Err(lformat!("{name}: в архиве не то, что собиралось", "{name}: the archive holds something other than what was built"));
		}
		n += 1;
	}
	Ok(n)
}

/// Name hash in the .pac index: CRC32 (table 0xEDB88320) of the path inside the archive, starting with 0xFFFFFFFF, no final XOR.
///
/// Хеш имени в оглавлении .pac: CRC32 (таблица 0xEDB88320) пути внутри архива, начало 0xFFFFFFFF, без финального XOR.
pub fn fpac_hash(name: &str) -> u32 {
	let mut c = 0xFFFF_FFFFu32;
	for &b in name.as_bytes() {
		c ^= b as u32;
		for _ in 0..8 {
			c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
		}
	}
	c
}

/// Rebuilds a .pac: the same files (replaced ones, keyed by the lowercase path, come from the build's temporary file),
/// new ones are added; the index is sorted by name hash, the data follows in the same order. Large archives are never
/// loaded into memory whole. Returns (total files, replaced).
///
/// Пересобрать .pac: те же файлы (заменённые, ключ — путь в нижнем регистре, — из временного файла сборки), новые
/// добавляются; оглавление сортируется по хешу имени, данные — подряд в том же порядке. Большие архивы не грузятся
/// в память целиком. Возвращает (всего файлов, заменено).
pub fn rebuild(src: &Archive, replace: &std::collections::HashMap<String, Spooled>, spool: &Spool, out: &Path) -> Result<(usize, usize), String> {
	use std::io::{Read, Seek, SeekFrom, Write};
	let mut items: Vec<(String, Result<usize, Spooled>)> = Vec::with_capacity(src.entries.len());
	let mut seen = std::collections::HashSet::new();
	let mut replaced = 0;
	for (i, e) in src.entries.iter().enumerate() {
		let key = e.name.to_lowercase();
		seen.insert(key.clone());
		match replace.get(&key) {
			Some(s) => {
				items.push((e.name.clone(), Err(*s)));
				replaced += 1;
			}
			None => items.push((e.name.clone(), Ok(i))),
		}
	}
	let mut added: Vec<(&String, &Spooled)> = replace.iter().filter(|(k, _)| !seen.contains(*k)).collect();
	added.sort_by(|a, b| a.0.cmp(b.0));
	for (name, s) in added {
		items.push((name.clone(), Err(*s)));
		replaced += 1;
	}
	items.sort_by_cached_key(|(name, _)| (fpac_hash(name), name.clone()));
	let n = items.len();
	let mut names: Vec<u8> = Vec::new();
	let mut name_offs = Vec::with_capacity(n);
	for (name, _) in &items {
		name_offs.push(16 + 32 * n + names.len());
		names.extend_from_slice(name.as_bytes());
		names.push(0);
	}
	let data_start = 16 + 32 * n + names.len();
	if data_start > u32::MAX as usize {
		return Err(tr("слишком большое оглавление .pac", "the .pac table of contents is too large").into());
	}
	let mut toc: Vec<u8> = Vec::with_capacity(32 * n);
	let mut pos = data_start as u64;
	for (k, (name, s)) in items.iter().enumerate() {
		let size = match s {
			Ok(i) => src.entries[*i].size,
			Err(sp) => sp.size,
		};
		toc.extend_from_slice(&(fpac_hash(name) as u64).to_le_bytes());
		toc.extend_from_slice(&(name_offs[k] as u64).to_le_bytes());
		toc.extend_from_slice(&size.to_le_bytes());
		toc.extend_from_slice(&pos.to_le_bytes());
		pos += size;
	}
	let tmp = out.with_extension("pac.part");
	let res = (|| -> Result<(), String> {
		let err = |e: std::io::Error| format!("{}: {e}", tmp.display());
		let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp).map_err(err)?);
		w.write_all(b"FPAC").map_err(err)?;
		w.write_all(&(n as u32).to_le_bytes()).map_err(err)?;
		w.write_all(&(data_start as u32).to_le_bytes()).map_err(err)?;
		w.write_all(&1u32.to_le_bytes()).map_err(err)?;
		w.write_all(&toc).map_err(err)?;
		w.write_all(&names).map_err(err)?;
		let mut f = std::fs::File::open(&src.path).map_err(|e| format!("{}: {e}", src.path.display()))?;
		let mut sp = std::fs::File::open(&spool.path).map_err(|e| format!("{}: {e}", spool.path.display()))?;
		let mut buf = vec![0u8; 1 << 20];
		for (_, s) in &items {
			let (from, from_path, start, size) = match s {
				Ok(i) => (&mut f, &src.path, src.entries[*i].offset, src.entries[*i].size),
				Err(x) => (&mut sp, &spool.path, x.offset, x.size),
			};
			from.seek(SeekFrom::Start(start)).map_err(|x| format!("{}: {x}", from_path.display()))?;
			let mut left = size as usize;
			while left > 0 {
				let k = left.min(buf.len());
				from.read_exact(&mut buf[..k]).map_err(|x| format!("{}: {x}", from_path.display()))?;
				w.write_all(&buf[..k]).map_err(err)?;
				left -= k;
			}
		}
		w.flush().map_err(err)?;
		Ok(())
	})();
	if let Err(e) = res {
		let _ = std::fs::remove_file(&tmp);
		return Err(e);
	}
	std::fs::rename(&tmp, out).map_err(|e| {
		let _ = std::fs::remove_file(&tmp);
		format!("{}: {e}", out.display())
	})?;
	Ok((n, replaced))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn fpac_rebuild() {
		assert_eq!(fpac_hash("system/clearicon_en.png"), 0x07d9_9e12);
		let d = std::env::temp_dir().join(format!("fpac_test_{}", std::process::id()));
		std::fs::create_dir_all(&d).unwrap();
		let empty = d.join("e.pac");
		let mut e = b"FPAC".to_vec();
		e.extend_from_slice(&0u32.to_le_bytes());
		e.extend_from_slice(&16u32.to_le_bytes());
		e.extend_from_slice(&1u32.to_le_bytes());
		std::fs::write(&empty, &e).unwrap();
		let src = Archive::open(&empty).unwrap();
		assert!(src.entries.is_empty());
		let spool = Spool::create(&d.join("sp.tmp")).unwrap();
		let other = spool.put(b"other!").unwrap();
		let mut rep = std::collections::HashMap::new();
		rep.insert("script_en/scena/a.dat".to_string(), spool.put(b"AAAA").unwrap());
		rep.insert("table_en/t_name.tbl".to_string(), spool.put(b"#TBL..").unwrap());
		let p1 = d.join("one.pac");
		assert_eq!(rebuild(&src, &rep, &spool, &p1).unwrap(), (2, 2));
		let a = Archive::open(&p1).unwrap();
		assert!(a.entries.windows(2).all(|w| fpac_hash(&w[0].name) <= fpac_hash(&w[1].name)));
		assert_eq!(verify_spooled(&p1, rep.iter().map(|(k, v)| (k.as_str(), *v))).unwrap(), 2);
		assert!(verify_spooled(&p1, [("table_en/t_name.tbl", other)]).is_err());
		assert!(verify_spooled(&p1, [("nope.bin", other)]).is_err());
		let mut rep2 = std::collections::HashMap::new();
		rep2.insert("script_en/scena/a.dat".to_string(), spool.put(b"BBBBBB").unwrap());
		let p2 = d.join("two.pac");
		assert_eq!(rebuild(&a, &rep2, &spool, &p2).unwrap(), (2, 1));
		let b = Archive::open(&p2).unwrap();
		let get = |x: &Archive, n: &str| x.read(x.entries.iter().find(|e| e.name == n).unwrap()).unwrap();
		assert_eq!(get(&b, "script_en/scena/a.dat"), b"BBBBBB");
		assert_eq!(get(&b, "table_en/t_name.tbl"), b"#TBL..");
		drop(spool);
		assert!(Archive::open(&d.join("sp.tmp")).is_err());
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn frame_roundtrip() {
		let d: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
		let z = lz4_frame(&d);
		assert!(is_lz4_frame(&z));
		assert_eq!(&z[4..6], &[0x6C, 0x70], "флаги и размер блока — как у текстур Sky 2nd");
		assert_eq!(lz4_unframe(&z).unwrap(), d);
	}

	/// A real texture from an unpacked Sky 2nd (if it is on disk): decompress, compress back, decompress gives the same.
	///
	/// Настоящая текстура из разобранной Sky 2nd (если есть на диске): разжать, сжать обратно, разжать — то же самое.
	#[test]
	fn sky2_texture() {
		let Ok(path) = std::env::var("LIBERL_SKY2_ICONS_DDS") else { return };
		let Ok(raw) = std::fs::read(path) else { return };
		if !is_lz4_frame(&raw) {
			return;
		}
		let dds = lz4_unframe(&raw).unwrap();
		assert_eq!(&dds[..4], b"DDS ");
		let z = lz4_frame(&dds);
		assert_eq!(&z[..14], &raw[..14], "заголовок кадра как у игры");
		assert_eq!(lz4_unframe(&z).unwrap(), dds);
	}
}
