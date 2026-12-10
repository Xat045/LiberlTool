//! Batch jobs: decompile, build and extract for Trails in the Sky 1st Chapter and 2nd Chapter.
//!
//! Пакетная обработка: Trails in the Sky 1st Chapter, 2nd Chapter (LiberlTool).

#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{bjson, dds, fnt, pac, scena, tbl, tbl_json};

/// Where a job writes its log and progress (the program window or the console).
///
/// Куда задание пишет журнал и ход работы (окно программы или консоль).
pub trait Sink: Sync {
	fn log(&self, s: &str);
	fn progress(&self, done: usize, total: usize);
	fn cancelled(&self) -> bool { false }
	/// which file is being processed (for the window's status line: the name and how many are left)
	///
	/// какой файл сейчас в работе (для строки состояния окна: имя и сколько осталось)
	fn current(&self, _name: &str) {}
	/// how long a file took (for LOG\LOG.txt next to the program)
	///
	/// сколько шёл файл (для LOG\LOG.txt рядом с программой)
	fn file_time(&self, _name: &str, _d: std::time::Duration) {}
	fn kind_done(&self, _kind: &str) {}
	fn plan(&self, _key: &str, _shown: &str, _files: usize) {}
	fn part_done(&self, _key: &str) {}
}

fn wildcard(pat: &[char], s: &[char]) -> bool {
	match (pat.first(), s.first()) {
		(None, None) => true,
		(Some('*'), _) => wildcard(&pat[1..], s) || (!s.is_empty() && wildcard(pat, &s[1..])),
		(Some('?'), Some(_)) => wildcard(&pat[1..], &s[1..]),
		(Some(a), Some(b)) if a == b => wildcard(&pat[1..], &s[1..]),
		_ => false,
	}
}

/// Whether a file name (without extension) matches the mask.
///
/// Совпадает ли имя файла (без расширения) с маской.
pub fn mask_match(mask: &str, stem: &str) -> bool {
	let pats: Vec<&str> = mask.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
	if pats.is_empty() {
		return true;
	}
	let s: Vec<char> = stem.to_lowercase().chars().collect();
	pats.iter().any(|p| {
		let p = p.to_lowercase();
		let full: Vec<char> = p.chars().collect();
		let base = p.split('.').next().unwrap_or(&p).to_string();
		let bc: Vec<char> = base.chars().collect();
		wildcard(&full, &s) || (p.contains('.') && bc.iter().any(|&c| c != '*' && c != '?') && wildcard(&bc, &s))
	})
}
pub const MANIFEST: &str = ".kiseki_manifest.tsv";
pub const PATHS: &str = ".kiseki_paths.tsv";
pub const STATE: &str = ".kiseki_state.tsv";
/// project folder (archive name) -> archive file it was decompiled from
///
/// папка проекта (имя архива) -> файл архива, из которого она декомпилирована
pub const ARCHIVES: &str = ".kiseki_archives.tsv";
pub const LOOSE: &str = ".kiseki_loose.tsv";
pub const ORIG_DIR: &str = "_original";
pub const EXTRACT_DIR: &str = "_extracted";

pub fn orig_dir(proj: &Path) -> PathBuf {
	let own = proj.join(ORIG_DIR);
	let in_section = proj.parent().and_then(|s| s.file_name()).is_some_and(|s| SECTIONS.iter().any(|x| s.to_string_lossy() == *x));
	match (in_section, proj.file_name(), proj.parent().and_then(|s| s.parent())) {
		(true, Some(name), Some(root)) if !own.is_dir() => root.join(ORIG_DIR).join(name),
		_ => own,
	}
}

pub fn orig_of_file(file: &Path) -> Option<PathBuf> {
	for a in file.ancestors().skip(1) {
		if a.parent().and_then(|s| s.file_name()).is_some_and(|s| SECTIONS.iter().any(|x| s.to_string_lossy() == *x)) {
			let d = orig_dir(a);
			if d.is_dir() {
				return Some(d);
			}
		}
		if a.join(ORIG_DIR).is_dir() {
			return Some(a.join(ORIG_DIR));
		}
	}
	None
}
pub const LIST_FILE: &str = "game_file_list.txt";
pub const MOD_DIR: &str = "Translation patch files";


#[derive(Clone, Debug)]
pub struct Options {
	pub game_dir: PathBuf,
	/// separate .pac archives instead of the whole folder (empty: the whole game_dir)
	///
	/// отдельные архивы .pac вместо всей папки (пусто — вся папка game_dir)
	pub sources: Vec<PathBuf>,
	pub proj_dir: PathBuf,
	pub out_dir: PathBuf,
	pub scena: bool,
	pub tables: bool,
	pub textures: bool,
	/// decompile: textures as they are, in .dds (not converted to .png)
	///
	/// декомпиляция: текстуры как есть, в .dds (без перевода в .png)
	pub tex_dds: bool,
	/// decompile: tables to .json with all record fields and their names (otherwise .xlsx with the text only)
	///
	/// декомпиляция: таблицы в .json — все поля записей с названиями (иначе .xlsx — только текст)
	pub tables_json: bool,
	/// build: first check the translation of the changed scenes and tables (service codes, placeholders); if broken, don't build
	///
	/// сборка: сначала проверить перевод изменённых сцен и таблиц (служебные коды, подстановки) — сломано: не собирать
	pub check: bool,
	/// other files (models, sounds, effects…) as they are, without conversion
	///
	/// остальные файлы (модели, звуки, эффекты…) — как есть, без преобразования
	pub other: bool,
	/// decompile: a file that can't be decompiled goes into the project as it is (otherwise it is skipped with a log entry)
	///
	/// декомпиляция: файл, который не разобрался, — в проект как есть (иначе пропустить, только запись в журнале)
	pub keep_failed: bool,
	pub mask: String,
	pub only_changed: bool,
	pub overwrite_edited: bool,
	/// game; None: detect from the folder (sora_1st.exe, sora_2nd.exe, the folder name)
	///
	/// игра; None — определить по папке (sora_1st.exe, sora_2nd.exe, имя папки)
	pub game: Option<super::game::Game>,
	/// decompile: only these archives of the game folder (lowercase: "pac/steam/script_en.pac"); None: all
	///
	/// декомпиляция: только эти архивы папки игры (в нижнем регистре: «pac/steam/script_en.pac»); None — всё
	pub include: Option<Vec<String>>,
	/// build: only project files with these path prefixes (lowercase, with "/" at the end); None: all
	///
	/// сборка: только файлы проекта с этими началами пути (в нижнем регистре, с «/» на конце); None — всё
	pub build_only: Option<Vec<String>>,
}

/// Chooses the game for a job: the given one, otherwise detected from the game or project folder.
///
/// Выбрать игру для задания: явно указанная, иначе по папке игры или проекта.
pub fn pick_game(o: &Options) -> super::game::Game {
	use super::game;
	let g = o
		.game
		.or_else(|| if o.sources.is_empty() { game::detect(&o.game_dir) } else { o.sources.first().and_then(|f| game::detect(f.parent()?)) })
		.or_else(|| game::detect(&o.proj_dir))
		.unwrap_or(game::Game::Sky1);
	game::set(g);
	g
}

/// The project folder is already used by another game; they must not be mixed.
///
/// Папка проекта уже занята другой игрой — нельзя смешивать.
fn project_mismatch(o: &Options, g: super::game::Game) -> Option<String> {
	use super::game::Game;
	let pg = std::fs::read_to_string(super::game::marker(&o.proj_dir)).ok().and_then(|s| Game::from_key(&s))?;
	(pg != g).then(|| lformat!("Папка проекта {} — для игры {}, а сейчас выбрана {}. Укажите для этой игры другую папку проекта.", "The project folder {} is for {}, but {} is selected now. Choose another project folder for this game.", o.proj_dir.display(), pg.name(), g.name()))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
	Scena,
	Table,
	Texture,
	Font,
	Json,
	Other,
}

impl Kind {
	fn code(self) -> &'static str {
		match self { Kind::Scena => "s", Kind::Table => "t", Kind::Texture => "x", Kind::Font => "f", Kind::Json => "j", Kind::Other => "o" }
	}
	fn from_code(c: &str) -> Option<Kind> {
		Some(match c { "s" => Kind::Scena, "t" => Kind::Table, "x" => Kind::Texture, "f" => Kind::Font, "j" => Kind::Json, "o" => Kind::Other, _ => return None })
	}
	fn label(self) -> &'static str {
		match self {
			Kind::Scena => tr("скрипты (диалоги)", "scripts (dialogues)"),
			Kind::Table => tr("таблицы", "tables"),
			Kind::Texture => tr("текстуры", "textures"),
			Kind::Font => tr("шрифты (таблица букв)", "fonts (letter table)"),
			Kind::Json => tr("данные (двоичный JSON → текст)", "data (binary JSON → text)"),
			Kind::Other => tr("прочие файлы (как есть)", "other files (as they are)"),
		}
	}
}

#[derive(Default, Debug)]
pub struct Summary {
	pub ok: usize,
	pub skipped: usize,
	pub failed: usize,
	pub warnings: usize,
	/// already done and unchanged
	///
	/// уже были готовы и не менялись
	pub same: usize,
	/// the build was stopped by the translation check: what is broken
	///
	/// сборка остановлена проверкой перевода: что сломано
	pub check: Vec<String>,
}

fn kind_of(vpath: &str) -> Option<Kind> {
	let p = vpath.to_lowercase();
	let lang_dir = |base: &str| p.split('/').next().is_some_and(|d| d == base || d.strip_prefix(base).is_some_and(|x| x.len() > 1 && x.starts_with('_') && x[1..].chars().all(|c| c.is_ascii_alphabetic())));
	if lang_dir("script") && p.ends_with(".dat") {
		Some(Kind::Scena)
	} else if lang_dir("table") && p.ends_with(".tbl") {
		Some(Kind::Table)
	} else if p.ends_with(".fnt") && p.split('/').any(|s| s == "font") {
		Some(Kind::Font)
	} else if p.starts_with("asset") && p.ends_with(".dds") && p.split('/').any(|s| s == "image" || s.starts_with("image_")) {
		Some(Kind::Texture)
	} else {
		None
	}
}

/// Whether the file has a fragment that looks like text: letters and spaces in a row (UTF-8), at least 2 words.
///
/// Есть ли в файле похожий на текст фрагмент: подряд буквы и пробелы (UTF-8), хотя бы 2 слова.
fn has_text(d: &[u8]) -> bool {
	for chunk in d.split(|&b| b == 0) {
		if chunk.len() < 6 {
			continue;
		}
		if let Ok(s) = std::str::from_utf8(chunk) {
			let letters = s.chars().filter(|c| c.is_alphabetic()).count();
			if s.contains(' ') && letters >= 5 && letters * 2 >= s.chars().count() {
				return true;
			}
			let jp = s.chars().filter(|&c| ('\u{3040}'..='\u{30ff}').contains(&c) || ('\u{4e00}'..='\u{9fff}').contains(&c)).count();
			if jp >= 3 && jp * 2 >= s.chars().count() {
				return true;
			}
		}
	}
	false
}

fn enabled(o: &Options, k: Kind) -> bool {
	match k {
		Kind::Scena => o.scena,
		Kind::Table => o.tables,
		Kind::Texture | Kind::Font => o.textures,
		Kind::Json | Kind::Other => o.other,
	}
}

fn stem(vpath: &str) -> String {
	let name = vpath.rsplit('/').next().unwrap_or(vpath);
	name.split('.').next().unwrap_or(name).to_string()
}

fn fnv(d: &[u8]) -> u64 {
	let mut h: u64 = 0xcbf29ce484222325;
	for &b in d {
		h ^= b as u64;
		h = h.wrapping_mul(0x100000001b3);
	}
	h
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
	let Ok(rd) = std::fs::read_dir(dir) else { return };
	let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
	v.sort();
	for p in v {
		let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
		if p.is_dir() {
			if n == ORIG_DIR || n == EXTRACT_DIR || n.starts_with("_backup") || n.starts_with('.') || SECTIONS.contains(&n.as_str()) { continue }
			walk(&p, out);
		} else {
			out.push(p);
		}
	}
}

fn rel_str(p: &Path, base: &Path) -> String {
	p.strip_prefix(base).unwrap_or(p).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

pub const SECTIONS: [&str; 7] = ["Text for translation", "Textures", "Voices", "Music and sounds", "Models", "Video", "Other"];

/// Section of a project folder (archive name: script_en, image, bgm1, asset_common_model…).
///
/// Раздел папки проекта (имя архива: script_en, image, bgm1, asset_common_model…).
pub fn section_of(folder: &str) -> &'static str {
	let b = folder.to_lowercase();
	let sound = |s: &str| s == "se" || s.starts_with("se_") || s.starts_with("vfx") || s.starts_with("bgm") || s.starts_with("sound") || s.starts_with("music");
	if b.starts_with("script") || b.starts_with("table") {
		SECTIONS[0]
	} else if b.contains("image") {
		SECTIONS[1]
	} else if b.starts_with("voice") {
		SECTIONS[2]
	} else if sound(&b) {
		SECTIONS[3]
	} else if b.contains("model") || b.contains("cubemap") {
		SECTIONS[4]
	} else if b.starts_with("movie") {
		SECTIONS[5]
	} else {
		SECTIONS[6]
	}
}

/// The project folder has section folders: then each archive is its own project "<section>\<archive name>"
/// (with its own _original and service files).
///
/// В папке проекта есть папки разделов: тогда каждый архив — свой проект «<раздел>\<имя архива>»
/// (со своими _original и служебными файлами).
pub fn uses_sections(proj: &Path) -> bool {
	SECTIONS.iter().any(|s| proj.join(s).is_dir())
}

/// Projects inside the section folders: (path from the project folder, "Text for translation/script_en", folder).
///
/// Проекты в папках разделов: (путь от папки проекта «Текст для перевода/script_en», папка).
pub fn section_projects(proj: &Path) -> Vec<(String, PathBuf)> {
	let mut v = Vec::new();
	for s in SECTIONS {
		for e in std::fs::read_dir(proj.join(s)).into_iter().flatten().flatten() {
			let n = e.file_name().to_string_lossy().to_string();
			if e.path().is_dir() && !n.starts_with('.') && !n.starts_with('_') {
				v.push((format!("{s}/{n}"), e.path()));
			}
		}
	}
	v.sort();
	v
}

/// Folder name of an archive in a section: "pac/steam/script_en.pac" → script_en.
///
/// Имя папки архива в разделе: «pac/steam/script_en.pac» → script_en.
fn item_name(key: &str) -> String {
	let k = key.split('#').next().unwrap_or(key).trim_end_matches('/');
	let last = k.rsplit('/').next().unwrap_or(k);
	last.split('.').next().unwrap_or(last).to_string()
}

/// Project folder of an archive: the section where it already exists, otherwise its own section.
///
/// Папка проекта архива: уже есть в каком-то разделе — там, иначе — в своём разделе.
pub fn section_project_for(proj: &Path, key: &str) -> PathBuf {
	let name = item_name(key);
	if let Some(s) = SECTIONS.iter().find(|s| proj.join(s).join(&name).is_dir()) {
		return proj.join(s).join(&name);
	}
	proj.join(section_of(&name)).join(name)
}

fn add_summary(a: &mut Summary, b: Summary) {
	a.ok += b.ok;
	a.skipped += b.skipped;
	a.failed += b.failed;
	a.warnings += b.warnings;
	a.same += b.same;
	a.check.extend(b.check);
}

#[derive(Clone)]
enum Src {
	Loose(PathBuf),
	Packed(Arc<pac::Archive>, usize),
}

impl Src {
	fn read(&self) -> Result<Vec<u8>, String> {
		match self {
			Src::Loose(p) => std::fs::read(p).map_err(|e| format!("{}: {e}", p.display())),
			Src::Packed(a, i) => a.read(&a.entries[*i]),
		}
	}
	/// Folder in the project: the archive name (as in the game folder, without .pac); empty for loose files.
	///
	/// Папка в проекте: имя архива (как в папке игры, без .pac); у отдельных файлов — пусто.
	fn folder(&self) -> &str {
		match self {
			Src::Loose(_) => "",
			Src::Packed(a, _) => &a.label,
		}
	}
	/// Signature of the source file: whether it changed since the last decompile.
	///
	/// Подпись исходного файла: изменился ли он с прошлой декомпиляции.
	fn sig(&self) -> String {
		match self {
			Src::Loose(p) => stamp(p).map(|(s, t)| format!("{s}-{t}")).unwrap_or_default(),
			Src::Packed(a, i) => a.entries[*i].sig(),
		}
	}
	fn size(&self) -> u64 {
		match self {
			Src::Loose(p) => std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
			Src::Packed(a, i) => a.entries[*i].size,
		}
	}
}

/// Which files to decompile: the whole folder or the chosen archives. (file, path relative to the game folder)
///
/// Какие файлы разбирать: вся папка или выбранные архивы. (файл, путь относительно папки игры)
fn source_files(o: &Options) -> Vec<(PathBuf, String)> {
	if o.sources.is_empty() {
		let mut files = Vec::new();
		walk(&o.game_dir, &mut files);
		return files
			.into_iter()
			.map(|f| { let r = rel_str(&f, &o.game_dir); (f, r) })
			.filter(|(_, r)| match &o.include {
				Some(inc) => {
					let l = r.to_lowercase();
					inc.iter().any(|i| l == *i || l.starts_with(&format!("{i}/")))
				}
				None => true,
			})
			.collect();
	}
	o.sources.iter().map(|f| (f.clone(), rel_str(f, &source_base(o)))).collect()
}

/// Folder the paths are relative to (for loose files, their folder).
///
/// Папка, относительно которой считаются пути (для отдельных файлов — их папка).
pub fn source_base(o: &Options) -> PathBuf {
	if o.sources.is_empty() {
		return o.game_dir.clone();
	}
	o.sources[0].parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

/// Path of a loose file inside the game: leading folders are dropped up to a known one (script_en, table_en, asset…).
/// Translation mods put files into a folder of their own instead of pac: "RussianLanguage/script_en/a0000.dat" → "script_en/a0000.dat".
///
/// Путь отдельного файла внутри игры: лишние папки в начале отбрасываются до знакомой (script_en, table_en, asset…).
/// Русификаторы кладут файлы не в pac, а в свою папку: «RussianLanguage/script_en/a0000.dat» → «script_en/a0000.dat».
fn loose_key(lrel: &str) -> Option<String> {
	let parts: Vec<&str> = lrel.split('/').collect();
	(0..parts.len()).map(|k| parts[k..].join("/")).find(|sub| kind_of(sub).is_some())
}

/// A loose file that is not in the scene / table / texture lists: taken as "other" (with the "other files" option),
/// except the game's and the mod's service files (exe, dll, ini, readme…).
///
/// Отдельный файл, которого нет в списках сцен / таблиц / текстур: берётся как «прочий» (по галке «прочие файлы»),
/// кроме служебных файлов игры и русификатора (exe, dll, ini, readme…).
fn other_loose(lrel: &str) -> bool {
	let ext = lrel.rsplit_once('.').map_or("", |x| x.1);
	!matches!(ext, "exe" | "dll" | "ini" | "log" | "url" | "bat" | "cmd" | "txt" | "md" | "pdf" | "vdf" | "bak" | "lnk" | "zip" | "7z" | "rar")
		&& !lrel.split('/').any(|s| s.starts_with('.') || s.starts_with('_'))
}

/// All game files: path inside the archive -> source (a loose file wins over the archive).
///
/// Все файлы игры: путь внутри архива -> источник (отдельный файл важнее архива).
fn index_game(o: &Options, sink: &dyn Sink) -> BTreeMap<String, Src> {
	let files = source_files(o);
	let mut base: BTreeMap<String, Src> = BTreeMap::new();
	let mut loose: BTreeMap<String, Src> = BTreeMap::new();
	let mut archives = 0;
	for (f, rel) in files {
		let lrel = rel.to_lowercase();
		if lrel.ends_with(".pac") {
			match pac::Archive::open(&f) {
				Ok(mut a) => {
					archives += 1;
					a.label = rel[..rel.len() - 4].to_string();
					let a = Arc::new(a);
					for (i, e) in a.entries.iter().enumerate() {
						base.insert(e.name.to_lowercase(), Src::Packed(a.clone(), i));
					}
				}
				Err(e) => sink.log(&format!("⚠ {e}")),
			}
		} else if let Some(key) = loose_key(&lrel) {
			loose.insert(key, Src::Loose(f));
		} else if other_loose(&lrel) {
			loose.insert(lrel, Src::Loose(f));
		}
	}
	sink.log(&lformat!("  архивов: {archives}", "  archives: {archives}"));
	base.extend(loose);
	base
}

#[derive(Default)]
struct Manifest {
	map: BTreeMap<String, u64>,
}

impl Manifest {
	fn load(dir: &Path) -> Manifest {
		let mut m = Manifest::default();
		if let Ok(s) = std::fs::read_to_string(dir.join(MANIFEST)) {
			for l in s.lines() {
				if let Some((p, h)) = l.split_once('\t')
					&& let Ok(h) = u64::from_str_radix(h.trim(), 16) {
						m.map.insert(p.to_string(), h);
					}
			}
		}
		m
	}
	fn save(&self, dir: &Path) {
		let s: String = self.map.iter().map(|(p, h)| format!("{p}\t{h:016x}\n")).collect();
		let _ = write_atomic(&dir.join(MANIFEST), s.as_bytes());
	}
}

fn load_kv(p: &Path) -> BTreeMap<String, String> {
	let mut m = BTreeMap::new();
	if let Ok(s) = std::fs::read_to_string(p) {
		for l in s.lines() {
			let (k, v) = l.split_once('\t').unwrap_or((l, ""));
			if !k.is_empty() {
				m.insert(k.to_string(), v.to_string());
			}
		}
	}
	m
}

fn save_kv(p: &Path, m: &BTreeMap<String, String>) {
	let s: String = m.iter().map(|(k, v)| format!("{k}\t{v}\n")).collect();
	let _ = write_atomic(p, s.as_bytes());
}

/// Size and modification time of a file.
///
/// Размер и время изменения файла.
fn stamp(p: &Path) -> Option<(u64, u64)> {
	let m = std::fs::metadata(p).ok()?;
	let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
	Some((m.len(), t.as_secs() * 1_000_000_000 + t.subsec_nanos() as u64))
}

/// State of the project files: name -> (source signature, size, write time).
/// Lets the program skip finished work and avoid rereading gigabytes when building.
///
/// Состояние файлов проекта: имя -> (подпись исходника, размер, время записи).
/// Позволяет не переделывать готовое и не перечитывать гигабайты при сборке.
fn load_state(dir: &Path) -> HashMap<String, (String, u64, u64)> {
	let mut m = HashMap::new();
	if let Ok(s) = std::fs::read_to_string(dir.join(STATE)) {
		for l in s.lines() {
			let v: Vec<&str> = l.split('\t').collect();
			if v.len() == 4
				&& let (Ok(a), Ok(b)) = (v[2].parse(), v[3].parse()) {
					m.insert(v[0].to_string(), (v[1].to_string(), a, b));
				}
		}
	}
	m
}

fn save_state(dir: &Path, m: &HashMap<String, (String, u64, u64)>) {
	let mut keys: Vec<&String> = m.keys().collect();
	keys.sort();
	let s: String = keys.iter().map(|k| { let (a, b, c) = &m[*k]; format!("{k}\t{a}\t{b}\t{c}\n") }).collect();
	let _ = write_atomic(&dir.join(STATE), s.as_bytes());
}

/// What each project file is built into: name in the project -> (path inside the game, type).
///
/// Какой файл проекта во что собирается: имя в проекте -> (путь внутри игры, тип).
fn load_paths(dir: &Path) -> BTreeMap<String, (String, Kind)> {
	let mut m = BTreeMap::new();
	if let Ok(s) = std::fs::read_to_string(dir.join(PATHS)) {
		for l in s.lines() {
			let mut it = l.split('\t');
			if let (Some(p), Some(v), Some(k)) = (it.next(), it.next(), it.next())
				&& let Some(k) = Kind::from_code(k) {
					m.insert(p.to_string(), (v.to_string(), k));
				}
		}
	}
	m
}

fn save_paths(dir: &Path, m: &BTreeMap<String, (String, Kind)>) {
	let s: String = m.iter().map(|(p, (v, k))| format!("{p}\t{v}\t{}\n", k.code())).collect();
	let _ = write_atomic(&dir.join(PATHS), s.as_bytes());
}

enum Outcome {
	Ok(Option<String>),
	Skip(Option<String>),
	Same,
	Fail(String),
}

fn in_section(proj: &Path) -> bool {
	proj.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).is_some_and(|n| SECTIONS.contains(&n))
}

fn part_key(folder: &str) -> String {
	if folder.is_empty() { tr("файлы вне архивов", "files outside archives").to_string() } else { folder.to_string() }
}

fn run_parallel<T: Sync>(tasks: &[T], name: impl Fn(&T) -> String + Sync, kind: impl Fn(&T) -> &'static str + Sync, part: impl Fn(&T) -> String + Sync, sink: &dyn Sink, f: impl Fn(&T) -> Outcome + Sync) -> Summary {
	let total = tasks.len();
	let next = AtomicUsize::new(0);
	let done = AtomicUsize::new(0);
	let summary = Mutex::new(Summary::default());
	let full = std::sync::atomic::AtomicBool::new(false);
	let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
	sink.progress(0, total);
	std::thread::scope(|s| {
		for _ in 0..threads {
			s.spawn(|| loop {
				if sink.cancelled() || full.load(Ordering::SeqCst) { break }
				let i = next.fetch_add(1, Ordering::SeqCst);
				let Some(t) = tasks.get(i) else { break };
				sink.current(&name(t));
				let t0 = std::time::Instant::now();
				let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(t))).unwrap_or_else(|_| Outcome::Fail(tr("внутренняя ошибка программы", "internal program error").into()));
				sink.file_time(&name(t), t0.elapsed());
				{
					let mut sm = summary.lock().unwrap();
					let n = name(t);
					match out {
						Outcome::Ok(None) => sm.ok += 1,
						Outcome::Ok(Some(w)) => { sm.ok += 1; sm.warnings += 1; sink.log(&format!("⚠ {n}: {w}")) }
						Outcome::Skip(Some(r)) => { sm.skipped += 1; sink.log(&format!("— {n}: {r}")) }
						Outcome::Skip(None) => sm.skipped += 1,
						Outcome::Same => sm.same += 1,
						Outcome::Fail(e) if disk_full(&e) => {
							sm.failed += 1;
							if !full.swap(true, Ordering::SeqCst) {
								sink.log(tr("✖ ДИСК ЗАПОЛНЕН — работа остановлена. Освободите место или выберите папку на другом диске и запустите снова", "✖ DISK FULL: work stopped. Free some space or choose a folder on another disk and run again"));
								sink.log(tr("  (уже готовые файлы останутся, повторный запуск продолжит с того же места).", "  (finished files stay, a new run continues from the same place)."));
							}
						}
						Outcome::Fail(e) => { sm.failed += 1; sink.log(&format!("✖ {n}: {e}")) }
					}
				}
				sink.kind_done(kind(t));
				let p = part(t);
				if !p.is_empty() {
					sink.part_done(&p);
				}
				let d = done.fetch_add(1, Ordering::SeqCst) + 1;
				sink.progress(d, total);
			});
		}
	});
	summary.into_inner().unwrap()
}

fn report(sink: &dyn Sink, what: &str, s: &Summary) {
	sink.log(&lformat!("Готово ({what}): успешно {}{}, пропущено (нет текста или файл уже изменён вами) {}, ошибок {}{}", "Done ({what}): {} ok{}, {} skipped (no text or the file was edited by you), {} errors{}",
		s.ok,
		if s.same > 0 { lformat!(", уже были готовы {}", ", {} were already done", s.same) } else { String::new() },
		s.skipped,
		s.failed,
		if s.warnings > 0 { lformat!(", предупреждений {}", ", {} warnings", s.warnings) } else { String::new() }
	));
}

fn proj_name(vpath: &str, k: Kind) -> String {
	let base = vpath.rsplit_once('.').map(|x| x.0).unwrap_or(vpath);
	match k {
		Kind::Scena => format!("{base}.json"),
		Kind::Table => format!("{base}.xlsx"),
		Kind::Texture => format!("{base}.png"),
		Kind::Font => format!("{base}.json"),
		Kind::Json | Kind::Other => vpath.to_string(),
	}
}

fn mask_ok(o: &Options, vpath: &str) -> bool {
	let name = vpath.rsplit('/').next().unwrap_or(vpath);
	mask_match(&o.mask, &stem(vpath)) || mask_match(&o.mask, name)
}

/// Translation check before building: changed scenes and tables against the originals in _original (their English
/// text goes to a temporary folder next to the translation); the same as the error sections of the Compare checks.
///
/// Проверка перевода перед сборкой: изменённые сцены и таблицы против оригиналов из _original (их английский текст —
/// во временную папку, рядом с переводом) — то же, что раздел «ошибка» автопроверок Сверки.
fn check_translation(tasks: &[(String, String, Kind, PathBuf)], originals: &BTreeMap<String, PathBuf>) -> Vec<String> {
	let tmp = std::env::temp_dir().join(format!("liberl_check_{}", std::process::id()));
	let mut list = Vec::new();
	for (pname, vpath, k, f) in tasks.iter().filter(|t| matches!(t.2, Kind::Scena | Kind::Table)) {
		let Some(raw) = originals.get(vpath).and_then(|p| std::fs::read(p).ok()) else { continue };
		let en = match k {
			Kind::Scena => scena::decompile(&raw).ok().map(|(j, _)| j.into_bytes()),
			_ if pname.to_lowercase().ends_with(".json") => tbl_json::decompile(&raw).ok(),
			_ => tbl::decompile(&raw, vpath.rsplit('/').next().unwrap_or(vpath)).ok().map(|(b, _, _)| b),
		};
		let Some(en) = en else { continue };
		let p = tmp.join(pname);
		if let Some(d) = p.parent() {
			let _ = std::fs::create_dir_all(d);
		}
		if std::fs::write(&p, en).is_ok() {
			list.push((pname.clone(), p, f.clone()));
		}
	}
	let found = if list.is_empty() { Vec::new() } else { super::compare::check_files(&list) };
	let _ = std::fs::remove_dir_all(&tmp);
	found
}

/// Writes to the log what is broken (the first 30) and what to do.
///
/// В журнал: что сломано (первые 30) и что делать.
pub fn log_check(sink: &dyn Sink, found: &[String]) {
	sink.log(&lformat!("✖ Сборка остановлена: в переводе сломаны служебные коды или подстановки — {}:", "✖ Build stopped: service codes or placeholders are broken in the translation: {}:", found.len()));
	for f in found.iter().take(30) {
		sink.log(&format!("  · {f}"));
	}
	if found.len() > 30 {
		sink.log(&lformat!("  … и ещё {}", "  … and {} more", found.len() - 30));
	}
	sink.log(tr("  Исправьте их (подробно — во вкладке «Проверки» Сверки) или соберите всё равно.", "  Fix them (details are in the Checks tab of LiberlCompare) or build anyway."));
}

/// Decompile. If the project folder has section folders, each archive goes into its own section folder (`section_project_for`).
///
/// Декомпиляция. В папке проекта есть папки разделов — каждый архив в свою папку раздела (`section_project_for`).
fn decompile_run(o: &Options, sink: &dyn Sink) -> Summary {
	if !o.sources.is_empty() || !uses_sections(&o.proj_dir) {
		return decompile_one(o, sink);
	}
	let scan = scan_game(&o.game_dir);
	let keys: Vec<String> = match &o.include {
		Some(v) => v.clone(),
		None => scan.iter().map(|s| s.key.clone()).collect(),
	};
	let mut by: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
	for k in keys {
		by.entry(section_project_for(&o.proj_dir, &k)).or_default().push(k);
	}
	sink.log(&lformat!("В папке проекта есть папки разделов — каждый архив разбирается в свою папку раздела ({}).", "The project folder has section folders: each archive is decompiled into its own section folder ({}).", by.len()));
	let files: std::collections::HashMap<&str, usize> = scan.iter().map(|s| (s.key.as_str(), s.counts.total())).collect();
	for (dir, inc) in &by {
		let shown = rel_str(dir, &o.proj_dir).replace('/', "\\");
		sink.plan(&shown, &shown, inc.iter().map(|k| files.get(k.as_str()).copied().unwrap_or(0)).sum());
	}
	let mut total = Summary::default();
	for (dir, inc) in by {
		if sink.cancelled() {
			break;
		}
		sink.log(&format!("— {}", rel_str(&dir, &o.proj_dir).replace('/', "\\")));
		let mut o2 = o.clone();
		o2.proj_dir = dir;
		o2.include = Some(inc);
		add_summary(&mut total, decompile_one(&o2, sink));
	}
	total
}

fn decompile_one(o: &Options, sink: &dyn Sink) -> Summary {
	if !(o.scena || o.tables || o.textures || o.other) {
		sink.log(tr("Не выбран ни один тип файлов.", "No file type selected."));
		return Summary { failed: 1, ..Summary::default() };
	}
	if o.sources.is_empty() && !o.game_dir.is_dir() {
		sink.log(&lformat!("Папка игры не найдена: {}", "Game folder not found: {}", o.game_dir.display()));
		return Summary { failed: 1, ..Summary::default() };
	}
	for f in &o.sources {
		if !f.is_file() {
			sink.log(&lformat!("Файл не найден: {}", "File not found: {}", f.display()));
			return Summary { failed: 1, ..Summary::default() };
		}
	}
	let g = pick_game(o);
	if let Some(m) = project_mismatch(o, g) {
		sink.log(&format!("✖ {m}"));
		return Summary { failed: 1, ..Summary::default() };
	}
	sink.log(&lformat!("Декомпиляция ({}): {} → {}", "Decompiling ({}): {} → {}", g.name(), o.game_dir.display(), o.proj_dir.display()));
	if let Some(inc) = &o.include {
		sink.log(&lformat!("  выбрано: {}", "  selected: {}", inc.join(", ")));
	}
	let index = index_game(o, sink);
	let _ = std::fs::create_dir_all(&o.proj_dir);
	super::game::remember(&o.proj_dir, g);
	{
		let mut arch = load_kv(&o.proj_dir.join(ARCHIVES));
		for src in index.values() {
			if let Src::Packed(a, _) = src {
				let abs = std::path::absolute(&a.path).unwrap_or(a.path.clone());
				arch.insert(a.label.clone(), abs.display().to_string());
			}
		}
		save_kv(&o.proj_dir.join(ARCHIVES), &arch);
		let mut loose = load_kv(&o.proj_dir.join(LOOSE));
		let base = source_base(o);
		for (v, src) in &index {
			if let Src::Loose(p) = src {
				let lz = std::fs::File::open(p).ok().and_then(|mut f| { use std::io::Read; let mut h = [0u8; 4]; f.read_exact(&mut h).ok().map(|_| pac::is_lz4_frame(&h)) }).unwrap_or(false);
				loose.insert(v.clone(), format!("{}{}", rel_str(p, &base), if lz { "\tlz4" } else { "" }));
			}
		}
		if !loose.is_empty() {
			save_kv(&o.proj_dir.join(LOOSE), &loose);
		}
	}
	let mut tasks: Vec<(String, Kind, Src)> = Vec::new();
	for (v, src) in &index {
		let k = kind_of(v).unwrap_or(Kind::Other);
		if !enabled(o, k) || !mask_ok(o, v) { continue }
		tasks.push((v.clone(), k, src.clone()));
	}
	for k in [Kind::Scena, Kind::Table, Kind::Texture, Kind::Font, Kind::Other] {
		let n = tasks.iter().filter(|t| t.1 == k).count();
		if n > 0 { sink.log(&lformat!("  {}: {n} файлов", "  {}: {n} files", if k == Kind::Other { tr("прочие файлы (двоичный JSON — текстом, остальное как есть)", "other files (binary JSON as text, the rest as they are)") } else { k.label() })) }
	}
	let other_size: u64 = tasks.iter().filter(|t| t.1 == Kind::Other).map(|t| t.2.size()).sum();
	if other_size > 0 {
		sink.log(&lformat!("  объём прочих файлов: {:.1} МБ", "  size of other files: {:.1} MB", other_size as f64 / 1048576.0));
	}
	if tasks.is_empty() {
		sink.log(tr("Подходящих файлов не найдено. Укажите папку игры (с папкой pac\\steam) или сами архивы .pac.", "No suitable files found. Choose the game folder (with the pac\\steam folder) or the .pac archives themselves."));
		return Summary { failed: 1, ..Summary::default() };
	}
	let _ = std::fs::create_dir_all(&o.proj_dir);
	let manifest = Mutex::new(Manifest::load(&o.proj_dir));
	let paths = Mutex::new(load_paths(&o.proj_dir));
	let state = Mutex::new(load_state(&o.proj_dir));

	if let Some(free) = free_space(&o.proj_dir) {
		let need: u64 = tasks.iter().map(|t| if t.1 == Kind::Texture { t.2.size() * 3 } else { t.2.size() }).sum();
		if need > free {
			sink.log(&lformat!("⚠ Может не хватить места: нужно примерно {:.1} ГБ, свободно {:.1} ГБ.", "⚠ There may not be enough space: about {:.1} GB needed, {:.1} GB free.",
				need as f64 / 1073741824.0,
				free as f64 / 1073741824.0
			));
		}
	}
	let per_file = !in_section(&o.proj_dir);
	if per_file {
		let mut parts: BTreeMap<String, usize> = BTreeMap::new();
		for t in &tasks {
			*parts.entry(part_key(t.2.folder())).or_default() += 1;
		}
		for (k, n) in &parts {
			sink.plan(k, k, *n);
		}
	}
	let s = run_parallel(&tasks, |t| t.0.clone(), |t| t.1.label(), |t| if per_file { part_key(t.2.folder()) } else { String::new() }, sink, |(v, k0, src)| {
		let mut k = *k0;
		let folder_join = |name: String| if src.folder().is_empty() { name } else { format!("{}/{}", src.folder(), name) };
		if k == Kind::Texture && o.tex_dds {
			k = Kind::Other;
		}
		let mut pname = folder_join(proj_name(v, k));
		if k == Kind::Table && o.tables_json {
			pname = pname.strip_suffix(".xlsx").map_or(pname.clone(), |b| format!("{b}.json"));
		}
		let dst = o.proj_dir.join(&pname);
		let sig = src.sig();
		let check = |pname: &str| -> Option<Outcome> {
			let dst = o.proj_dir.join(pname);
			if let Some((s0, sz, t)) = state.lock().unwrap().get(pname)
				&& *s0 == sig && stamp(&dst) == Some((*sz, *t)) {
					return Some(Outcome::Same);
				}
			if dst.exists() && !o.overwrite_edited {
				let known = manifest.lock().unwrap().map.get(pname).copied();
				let cur = std::fs::read(&dst).map(|d| fnv(&d)).ok();
				if known != cur {
					return Some(Outcome::Skip(Some(tr("вы изменили этот файл — не перезаписан, чтобы не потерять правки", "you edited this file: not overwritten, so your edits aren't lost").into())));
				}
			}
			None
		};
		if let Some(r) = check(&pname) {
			return r;
		}
		let data = match src.read() { Ok(d) => d, Err(e) => return Outcome::Fail(e) };
		let data = if v.to_lowercase().ends_with(".dds") && pac::is_lz4_frame(&data) {
			match pac::lz4_unframe(&data) {
				Ok(d) => d,
				Err(e) => return Outcome::Fail(lformat!("текстура не разжалась: {e}", "texture did not decompress: {e}")),
			}
		} else {
			data
		};
		if let Some(p) = dst.parent() { let _ = std::fs::create_dir_all(p); }
		let save_orig = || -> Result<(), String> {
			let op = orig_dir(&o.proj_dir).join(v);
			if let Some(p) = op.parent() { let _ = std::fs::create_dir_all(p); }
			std::fs::write(&op, &data).map_err(|e| e.to_string())
		};
		if k == Kind::Texture && !dds::supported(&data) {
			k = Kind::Other;
			pname = folder_join(v.clone());
			if let Some(r) = check(&pname) {
				return r;
			}
		}
		let dst = o.proj_dir.join(&pname);
		if let Some(p) = dst.parent() { let _ = std::fs::create_dir_all(p); }
		let first_kind = k;
		let mut json_warn = None;
		let failed = |e: String| -> Result<Option<String>, Outcome> { if o.keep_failed { Ok(Some(lformat!("{e}, в проекте как есть", "{e}, copied to the project as it is"))) } else { Err(Outcome::Skip(Some(lformat!("{e} — пропущен", "{e}: skipped")))) } };
		let mut tbl_res = (k == Kind::Table).then(|| tbl::decompile(&data, &pname));
		let textless = matches!(tbl_res, Some(Ok((_, 0, _))));
		let (bytes, warn): (Vec<u8>, Option<String>) = match k {
			Kind::Scena => match scena::decompile(&data) {
				Ok((json, _)) => {
					if let Err(e) = save_orig() { return Outcome::Fail(e) }
					(json.replace('\n', "\r\n").into_bytes(), None)
				}
				Err(_) if !has_text(&data) => {
					if !o.other { return Outcome::Skip(None) }
					if let Err(e) = save_orig() { return Outcome::Fail(e) }
					k = Kind::Other;
					(Vec::new(), None)
				}
				Err(e) => match failed(lformat!("сцена не разобралась: {e}", "scene not unpacked: {e}")) {
					Ok(w) => { json_warn = w; k = Kind::Other; (Vec::new(), None) }
					Err(r) => return r,
				},
			},
			Kind::Table if !o.other && textless => return Outcome::Skip(None),
			Kind::Table if o.tables_json || textless => match tbl_json::decompile(&data) {
				Ok(j) => {
					if !pname.to_lowercase().ends_with(".json") {
						pname = pname.strip_suffix(".xlsx").map_or(pname.clone(), |b| format!("{b}.json"));
						if let Some(r) = check(&pname) {
							return r;
						}
					}
					if let Err(e) = save_orig() { return Outcome::Fail(e) }
					(j, None)
				}
				Err(e) => match failed(lformat!("таблица не разобралась в JSON: {e}", "table not unpacked to JSON: {e}")) {
					Ok(w) => { json_warn = w; k = Kind::Other; (Vec::new(), None) }
					Err(r) => return r,
				},
			},
			Kind::Table => match tbl_res.take().unwrap_or_else(|| tbl::decompile(&data, &pname)) {
				Ok((book, _, _missing)) => {
					if let Err(e) = save_orig() { return Outcome::Fail(e) }
					(book, None)
				}
				Err(e) => match failed(lformat!("таблица не разобралась: {e}", "table not unpacked: {e}")) {
					Ok(w) => { json_warn = w; k = Kind::Other; (Vec::new(), None) }
					Err(r) => return r,
				},
			},
			Kind::Font => match fnt::decompile(&data) {
				Ok(j) => {
					if let Err(e) = save_orig() { return Outcome::Fail(e) }
					(j.replace('\n', "\r\n").into_bytes(), None)
				}
				Err(e) => match failed(lformat!("шрифт не разобрался: {e}", "the font was not decompiled: {e}")) {
					Ok(w) => { json_warn = w; k = Kind::Other; (Vec::new(), None) }
					Err(r) => return r,
				},
			},
			Kind::Texture => match dds::decompile(&data) {
				Ok(d) => {
					if let Err(e) = save_orig() { return Outcome::Fail(e) }
					(d.png, None)
				}
				Err(e) => match failed(lformat!("текстура не разобралась: {e}", "texture not unpacked: {e}")) {
					Ok(w) => { json_warn = w; k = Kind::Other; (Vec::new(), None) }
					Err(r) => return r,
				},
			},
			Kind::Other if bjson::is_bjson(&data) => match bjson::decompile(&data) {
				Ok(t) => {
					k = Kind::Json;
					(t.replace('\n', "\r\n").into_bytes(), None)
				}
				Err(_) => (data.clone(), None),
			},
			Kind::Json | Kind::Other => (data.clone(), None),
		};
		let dst = o.proj_dir.join(&pname);
		let (bytes, dst) = if k == Kind::Other && k != first_kind {
			pname = folder_join(v.clone());
			if let Some(r) = check(&pname) {
				return r;
			}
			let dst = o.proj_dir.join(&pname);
			if let Some(p) = dst.parent() { let _ = std::fs::create_dir_all(p); }
			(data.clone(), dst)
		} else {
			(bytes, dst)
		};
		let warn = warn.or(json_warn);
		if let Err(e) = write_atomic(&dst, &bytes) {
			return Outcome::Fail(lformat!("не удалось записать: {e}", "could not write: {e}"));
		}
		paths.lock().unwrap().insert(pname.clone(), (v.clone(), k));
		if let Some((sz, t)) = stamp(&dst) {
			state.lock().unwrap().insert(pname.clone(), (sig, sz, t));
		}
		manifest.lock().unwrap().map.insert(pname.clone(), fnv(&bytes));
		if matches!(k, Kind::Texture | Kind::Table) && folder_join(v.clone()) != pname {
			let raw = folder_join(v.clone());
			let rp = o.proj_dir.join(&raw);
			let known = manifest.lock().unwrap().map.get(&raw).copied();
			if known.is_some() && std::fs::read(&rp).map(|d| fnv(&d)).ok() == known {
				let _ = std::fs::remove_file(&rp);
				manifest.lock().unwrap().map.remove(&raw);
				paths.lock().unwrap().remove(&raw);
				state.lock().unwrap().remove(&raw);
			}
		}
		Outcome::Ok(warn)
	});
	manifest.into_inner().unwrap().save(&o.proj_dir);
	save_paths(&o.proj_dir, &paths.into_inner().unwrap());
	save_state(&o.proj_dir, &state.into_inner().unwrap());
	report(sink, tr("декомпиляция", "decompile"), &s);
	s
}

/// Build. The mod archive is always complete: everything in `_original` (the source files), with the rebuilt project
/// files on top. The chosen types, the mask and "changed only" decide only what is rebuilt; the rest is taken from the
/// original as it is.
///
/// Сборка. Архив мода всегда полный: всё, что лежит в `_original` (исходные файлы),
/// плюс поверх — заново собранные файлы проекта. Выбор типов/маски и «только изменённые»
/// определяют лишь то, что пересобирается; остальное берётся из оригинала как есть.
fn compile_run(o: &Options, sink: &dyn Sink) -> Summary {
	if !uses_sections(&o.proj_dir) {
		return compile_one(o, sink);
	}
	let mut subs: Vec<(String, PathBuf)> = section_projects(&o.proj_dir).into_iter().filter(|(_, d)| d.join(ARCHIVES).is_file() || d.join(MANIFEST).is_file()).collect();
	if o.proj_dir.join(ARCHIVES).is_file() || o.proj_dir.join(MANIFEST).is_file() {
		subs.insert(0, (String::new(), o.proj_dir.clone()));
	}
	if subs.is_empty() {
		sink.log(tr("В папках разделов нет разобранных архивов — сначала сделайте декомпиляцию в эту папку.", "The section folders have no decompiled archives: decompile into this folder first."));
		return Summary::default();
	}
	for (rel, _) in &subs {
		let shown = if rel.is_empty() { tr("папка проекта", "project folder").to_string() } else { rel.replace('/', "\\") };
		sink.plan(&shown, &shown, 0);
	}
	let mut total = Summary::default();
	for (rel, dir) in subs {
		let pre = if rel.is_empty() { String::new() } else { format!("{}/", rel.to_lowercase()) };
		let only = match &o.build_only {
			None => None,
			Some(v) => {
				let w: Vec<String> = v.iter().filter(|k| !pre.is_empty() || !SECTIONS.iter().any(|s| k.starts_with(&format!("{}/", s.to_lowercase())))).filter_map(|k| k.strip_prefix(&pre).map(str::to_string)).collect();
				if w.is_empty() {
					continue;
				}
				Some(w)
			}
		};
		sink.log(&format!("— {}", if rel.is_empty() { tr("папка проекта", "project folder").to_string() } else { rel.replace('/', "\\") }));
		let mut o2 = o.clone();
		o2.proj_dir = dir;
		o2.build_only = only;
		let s = compile_one(&o2, sink);
		let stop = !s.check.is_empty();
		add_summary(&mut total, s);
		if stop || sink.cancelled() {
			break;
		}
	}
	total
}

fn compile_one(o: &Options, sink: &dyn Sink) -> Summary {
	if !o.proj_dir.is_dir() {
		sink.log(&lformat!("Папка проекта не найдена: {}", "Project folder not found: {}", o.proj_dir.display()));
		return Summary { failed: 1, ..Summary::default() };
	}
	let g = pick_game(o);
	if let Some(m) = project_mismatch(o, g) {
		sink.log(&format!("✖ {m}"));
		return Summary { failed: 1, ..Summary::default() };
	}
	sink.log(&lformat!("Игра: {}", "Game: {}", g.name()));
	let manifest = Manifest::load(&o.proj_dir);
	let paths = load_paths(&o.proj_dir);
	let state = load_state(&o.proj_dir);
	let untouched = |pname: &str, f: &Path| -> bool {
		if let Some((_, sz, t)) = state.get(pname)
			&& stamp(f) == Some((*sz, *t)) {
				return true;
			}
		match manifest.map.get(pname) {
			Some(h) => std::fs::read(f).map(|d| fnv(&d)).ok() == Some(*h),
			None => false,
		}
	};
	let orig_dir = orig_dir(&o.proj_dir);
	let mut originals: BTreeMap<String, PathBuf> = BTreeMap::new();
	{
		let mut v = Vec::new();
		walk_all(&orig_dir, &mut v);
		for f in v {
			let rel = rel_str(&f, &orig_dir).to_lowercase();
			originals.insert(rel, f);
		}
	}
	let mut files = Vec::new();
	walk(&o.proj_dir, &mut files);
	let mut tasks: Vec<(String, String, Kind, PathBuf)> = Vec::new();
	let mut unchanged = 0;
	for f in files {
		let pname = rel_str(&f, &o.proj_dir);
		let low = pname.to_lowercase();
		let fname = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
		if fname.starts_with("~$") || fname.starts_with('.') { continue }
		if let Some(only) = &o.build_only
			&& !only.iter().any(|p| low.starts_with(p.as_str())) { continue }
		let base = pname.rsplit_once('.').map(|x| x.0.to_string()).unwrap_or(pname.clone());
		let (k, vpath) = if let Some((v, k)) = paths.get(&pname) {
			(*k, v.clone())
		} else if low.ends_with(".json") {
			let head = std::fs::read(&f).map(|d| String::from_utf8_lossy(&d[..d.len().min(200)]).into_owned()).unwrap_or_default();
			if fnt::looks_like(&head) {
				(Kind::Font, format!("{base}.fnt"))
			} else if scena::looks_like(&head) {
				(Kind::Scena, format!("{base}.dat"))
			} else {
				continue;
			}
		} else if low.ends_with(".xlsx") {
			(Kind::Table, format!("{base}.tbl"))
		} else if low.ends_with(".png") {
			(Kind::Texture, format!("{base}.dds"))
		} else {
			continue;
		};
		let vpath = vpath.to_lowercase();
		if k == Kind::Other {
			if !vpath.ends_with(".dds") && untouched(&pname, &f) {
				continue;
			}
			tasks.push((pname, vpath, k, f));
			continue;
		}
		if (k != Kind::Json && !enabled(o, k)) || !mask_ok(o, &vpath) { continue }
		if o.only_changed && k != Kind::Texture && (originals.contains_key(&vpath) || k == Kind::Json)
			&& untouched(&pname, &f) {
				unchanged += 1;
				continue;
			}
		tasks.push((pname, vpath, k, f));
	}
	sink.log(&lformat!("Сборка: {} → {}", "Building: {} → {}", o.proj_dir.display(), o.out_dir.display()));
	if let Some(only) = &o.build_only {
		sink.log(&lformat!("  выбрано: {}", "  selected: {}", only.iter().map(|x| x.trim_end_matches('/')).collect::<Vec<_>>().join(", ")));
	}
	for k in [Kind::Scena, Kind::Table, Kind::Texture, Kind::Font, Kind::Json, Kind::Other] {
		let n = tasks.iter().filter(|t| t.2 == k).count();
		if n > 0 {
			if k == Kind::Other {
				sink.log(&lformat!("  изменённые прочие файлы (войдут в архив как есть): {n}", "  changed other files (go into the archive as they are): {n}"))
			} else {
				sink.log(&lformat!("  пересобрать — {}: {n} файлов", "  rebuild {}: {n} files", k.label()))
			}
		}
	}
	{
		let mut seen: HashMap<&str, &str> = HashMap::new();
		for t in &tasks {
			if let Some(prev) = seen.insert(t.1.as_str(), t.0.as_str()) {
				sink.log(&lformat!("⚠ {} и {} — это один и тот же файл игры; в архив попадёт только один из них", "⚠ {} and {} are the same game file; only one of them will go into the archive", prev, t.0));
			}
		}
	}
	if unchanged > 0 {
		sink.log(&lformat!("  без изменений (берутся исходные файлы): {unchanged}", "  unchanged (source files are used): {unchanged}"));
	}
	if o.check {
		let found = check_translation(&tasks, &originals);
		if !found.is_empty() {
			log_check(sink, &found);
			return Summary { check: found, ..Summary::default() };
		}
	}
	if tasks.is_empty() && originals.is_empty() {
		sink.log(if unchanged > 0 || !load_paths(&o.proj_dir).is_empty() { tr("Нечего собирать — изменённых файлов нет.", "Nothing to build: no changed files.") } else { tr("Нечего собирать — сначала сделайте декомпиляцию в эту папку.", "Nothing to build: decompile into this folder first.") });
		return Summary::default();
	}
	if !tasks.is_empty() {
		let _ = std::fs::create_dir_all(&o.out_dir);
		let arch = load_kv(&o.proj_dir.join(ARCHIVES));
		let size_of = |label: &String, path: &String| {
			let p = PathBuf::from(path);
			let p = if p.is_file() { p } else { game_archive(&o.game_dir, label) };
			std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
		};
		let mut used: HashSet<&String> = HashSet::new();
		let mut edited = 0u64;
		for (pname, ..) in &tasks {
			edited += std::fs::metadata(o.proj_dir.join(pname)).map(|m| m.len()).unwrap_or(0);
			let low = pname.to_lowercase();
			if let Some(l) = arch.keys().filter(|l| low.starts_with(&format!("{}/", l.to_lowercase()))).max_by_key(|l| l.len()) {
				used.insert(l);
			}
		}
		let archives: u64 = used.iter().map(|l| size_of(l, &arch[*l])).sum();
		let need = rebuild_space(archives, edited);
		if let Some(free) = free_space(&o.out_dir).filter(|&f| f < need) {
			sink.log(&lformat!("✖ НЕ ХВАТИТ МЕСТА: для сборки нужно примерно {:.1} ГБ (временный файл и новые архивы), а на диске папки для собранного свободно {:.1} ГБ. Сборка не начиналась — освободите место или выберите другую папку.", "✖ NOT ENOUGH SPACE: the build needs about {:.1} GB (a temporary file and the new archives), but the disk of the output folder has {:.1} GB free. The build did not start. Free some space or choose another folder.",
				need as f64 / 1073741824.0,
				free as f64 / 1073741824.0
			));
			return Summary { failed: 1, ..Summary::default() };
		}
	}
	let spool = if !tasks.is_empty() {
		let _ = std::fs::create_dir_all(&o.out_dir);
		match pac::Spool::create(&o.out_dir.join(format!(".build_spool.{}.{}.tmp", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0)))) {
			Ok(sp) => Some(sp),
			Err(e) => {
				sink.log(&lformat!("✖ не удалось создать временный файл сборки: {e}", "✖ can't create the temporary build file: {e}"));
				return Summary { failed: 1, ..Summary::default() };
			}
		}
	} else {
		None
	};
	let spooled: Mutex<HashMap<String, pac::Spooled>> = Mutex::new(HashMap::new());
	let per_file = !in_section(&o.proj_dir);
	if per_file {
		let mut parts: BTreeMap<String, usize> = BTreeMap::new();
		for t in &tasks {
			*parts.entry(part_key(t.0.split_once('/').map(|x| x.0).unwrap_or(""))).or_default() += 1;
		}
		for (k, n) in &parts {
			sink.plan(k, k, *n);
		}
	}
	let mut s = run_parallel(&tasks, |t| t.0.clone(), |_| "", |t| if per_file { part_key(t.0.split_once('/').map(|x| x.0).unwrap_or("")) } else { String::new() }, sink, |(_pname, vpath, k, f)| {
		let data = match std::fs::read(f) { Ok(d) => d, Err(e) => return Outcome::Fail(lformat!("не удалось прочитать (закройте файл в других программах): {e}", "could not read (close the file in other programs): {e}")) };
		let orig = || originals.get(vpath).and_then(|p| std::fs::read(p).ok()).ok_or_else(|| lformat!("нет исходного файла в {ORIG_DIR} — декомпилируйте этот файл заново", "no source file in {ORIG_DIR}: decompile this file again"));
		let (bytes, warn) = match k {
			Kind::Scena => {
				let src = String::from_utf8_lossy(&data).into_owned();
				match scena::compile(&src) { Ok(b) => (b, None), Err(e) => return Outcome::Fail(e) }
			}
			Kind::Table => {
				let or = match orig() { Ok(x) => x, Err(e) => return Outcome::Fail(e) };
				let built = if _pname.to_lowercase().ends_with(".json") { tbl_json::compile(&data, &or).map(|b| (b, Vec::new())) } else { tbl::compile_checked(&data, &or) };
				match built {
					Ok((b, sk)) if sk.is_empty() => (b, None),
					Ok((b, sk)) => (b, Some(lformat!("служебные поля (имена файлов/моделей) переводить нельзя — оставлены как в оригинале: {}", "service fields (file and model names) must not be translated, left as in the original: {}", sk.join("; ")))),
					Err(e) => return Outcome::Fail(e),
				}
			}
			Kind::Texture => {
				let or = match orig() { Ok(x) => x, Err(e) => return Outcome::Fail(e) };
				match dds::compile(&data, &or) { Ok(r) => r, Err(e) => return Outcome::Fail(e) }
			}
			Kind::Font => match fnt::compile(&data) { Ok(b) => (b, None), Err(e) => return Outcome::Fail(e) },
			Kind::Json => match bjson::compile(&String::from_utf8_lossy(&data)) { Ok(b) => (b, None), Err(e) => return Outcome::Fail(e) },
			Kind::Other => (data, None),
		};
		let bytes = if super::game::current() == super::game::Game::Sky2 && vpath.ends_with(".dds") && !pac::is_lz4_frame(&bytes) { pac::lz4_frame(&bytes) } else { bytes };
		let Some(sp) = &spool else { return Outcome::Ok(warn) };
		match sp.put(&bytes) {
			Ok(x) => {
				spooled.lock().unwrap().insert(vpath.clone(), x);
			}
			Err(e) => return Outcome::Fail(lformat!("не удалось записать временный файл сборки (хватает ли места на диске?): {e}", "can't write the temporary build file (is there enough disk space?): {e}")),
		}
		Outcome::Ok(warn)
	});
	if sink.cancelled() {
		sink.log(tr("Остановлено — архив не записан.", "Stopped: the archive was not written."));
		return s;
	}
	if s.failed > 0 {
		sink.log(tr("⚠ В архив для файлов с ошибками взяты исходные версии.", "⚠ Source versions were used in the archive for files with errors."));
	}
	{
		let arch = load_kv(&o.proj_dir.join(ARCHIVES));
		let loose = load_kv(&o.proj_dir.join(LOOSE));
		let mut ready = spooled.into_inner().unwrap();
		let mut loose_n = 0;
		let mut by_label: BTreeMap<String, HashMap<String, pac::Spooled>> = BTreeMap::new();
		for (pname, vpath, k, _) in &tasks {
			let Some(b) = ready.remove(vpath) else { continue };
			let tail = proj_name(vpath, *k);
			let label = pname.strip_suffix(tail.as_str()).map(|x| x.trim_end_matches('/').to_string()).unwrap_or_default();
			let label = if label.is_empty() {
				arch.keys().filter(|l| pname.to_lowercase().starts_with(&format!("{}/", l.to_lowercase()))).max_by_key(|l| l.len()).cloned().unwrap_or_default()
			} else {
				label
			};
			if let Some(l) = loose.get(vpath).filter(|_| !arch.keys().any(|a| a.eq_ignore_ascii_case(&label)))
				&& let Some(sp) = &spool {
				let (rel, lz) = l.split_once('\t').map_or((l.as_str(), false), |(r, f)| (r, f == "lz4"));
				let dst = o.out_dir.join(rel.split('/').collect::<PathBuf>());
				let r = sp.read(b).and_then(|d| {
					let d = if lz && !pac::is_lz4_frame(&d) { pac::lz4_frame(&d) } else if !lz && pac::is_lz4_frame(&d) { pac::lz4_unframe(&d)? } else { d };
					let _ = std::fs::create_dir_all(dst.parent().unwrap_or(&o.out_dir));
					write_atomic(&dst, &d).map_err(|e| format!("{}: {e}", dst.display()))
				});
				match r {
					Ok(()) => loose_n += 1,
					Err(e) => { s.failed += 1; sink.log(&format!("✖ {pname}: {e}")); }
				}
				continue;
			}
			if label.is_empty() {
				sink.log(&lformat!("⚠ {pname}: не понятно, к какому архиву относится файл — пропущен", "⚠ {pname}: unclear which archive the file belongs to, skipped"));
				continue;
			}
			by_label.entry(label).or_default().insert(vpath.clone(), b);
		}
		if loose_n > 0 {
			sink.log(&lformat!("Файлы вне архивов (как в переводе): {loose_n} — записаны в {} по своим путям", "Files outside archives (as in the translation): {loose_n}, written to {} under their own paths", o.out_dir.display()));
		}
		if by_label.is_empty() && loose_n == 0 {
			sink.log(tr("Изменённых файлов для архивов нет — архивы не пересобирались.", "No changed files for the archives: archives were not rebuilt."));
		}
		let src_of = |label: &String| arch.get(label).map(PathBuf::from).filter(|p| p.is_file()).unwrap_or_else(|| game_archive(&o.game_dir, label));
		let need: u64 = by_label.keys().map(|l| std::fs::metadata(src_of(l)).map(|m| m.len()).unwrap_or(0)).sum();
		if let Some(free) = free_space(&o.out_dir).filter(|&f| f < need + (need >> 5)) {
			s.failed += 1;
			sink.log(&lformat!("✖ НЕ ХВАТИТ МЕСТА: архивы ({}) займут ≈ {:.1} ГБ, а на диске папки для собранного свободно {:.1} ГБ. Архивы не собирались — освободите место или выберите другую папку.", "✖ NOT ENOUGH SPACE: the archives ({}) need ≈ {:.1} GB, but the output folder's disk has {:.1} GB free. The archives were not built: free some space or choose another folder.",
				by_label.len(),
				need as f64 / 1073741824.0,
				free as f64 / 1073741824.0
			));
			by_label.clear();
		}
		for (label, replace) in &by_label {
			let src_path = src_of(label);
			let a = match pac::Archive::open(&src_path) {
				Ok(a) => a,
				Err(e) => {
					s.failed += 1;
					sink.log(&lformat!("✖ {label}: нет исходного архива ({e}). Укажите папку игры или файл, из которого декомпилировали.", "✖ {label}: no source archive ({e}). Choose the game folder or the file you decompiled from."));
					continue;
				}
			};
			let dst = o.out_dir.join(format!("{label}.pac").split('/').collect::<PathBuf>());
			if same_file(&dst, &src_path) {
				s.failed += 1;
				sink.log(&lformat!("✖ {}: нельзя собирать поверх исходного архива — выберите другую папку для собранного", "✖ {}: can't build over the source archive, choose another output folder", dst.display()));
				continue;
			}
			let _ = std::fs::create_dir_all(dst.parent().unwrap());
			sink.log(&lformat!("  собираю {label}.pac …", "  building {label}.pac …"));
			let Some(sp) = &spool else { continue };
			match pac::rebuild(&a, replace, sp, &dst) {
				Ok((n, r)) => {
					sink.log(&lformat!("Архив: {} — файлов {n}, заменено {r}", "Archive: {}, {n} files, {r} replaced", dst.display()));
					match pac::verify_spooled(&dst, replace.iter().map(|(k, v)| (k.as_str(), *v))) {
						Ok(c) => sink.log(&lformat!("  проверено: архив читается, заменённые файлы ({c}) на месте", "  verified: the archive reads, replaced files ({c}) are in place")),
						Err(e) => {
							s.failed += 1;
							sink.log(&lformat!("✖ {label}.pac записан с ошибкой: {e}. Соберите заново; если повторится — проверьте диск", "✖ {label}.pac was written with an error: {e}. Build again; if it happens again, check the disk"));
						}
					}
				}
				Err(e) => {
					s.failed += 1;
					sink.log(&format!("✖ {label}.pac: {e}"));
				}
			}
		}
		sink.log(tr("Пересобраны только архивы, в которых что-то изменено. Скопируйте их в папку игры с заменой (оригиналы сохраните).", "Only archives with changes were rebuilt. Copy them into the game folder, replacing the files (keep the originals)."));
	}
	report(sink, tr("сборка", "build"), &s);
	s
}

/// The same file, even if the paths are written differently (case, "..", a trailing "\\").
///
/// Один и тот же файл, даже если пути записаны по-разному (регистр, «..», «\» на конце).
fn same_file(a: &Path, b: &Path) -> bool {
	if a == b {
		return true;
	}
	match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
		(Ok(x), Ok(y)) => x == y,
		_ => {
			let norm = |p: &Path| std::path::absolute(p).unwrap_or(p.to_path_buf()).to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
			norm(a) == norm(b)
		}
	}
}

/// Writes through a temporary file: if the program is closed in the middle, the previous file is not left cut off.
///
/// Запись через временный файл: если программу закроют посреди записи, прежний файл не окажется обрезанным.
fn write_atomic(dst: &Path, data: &[u8]) -> std::io::Result<()> {
	let mut name = dst.file_name().map(|n| n.to_os_string()).unwrap_or_default();
	name.push(".part");
	let tmp = dst.with_file_name(name);
	if let Err(e) = std::fs::write(&tmp, data) {
		let _ = std::fs::remove_file(&tmp);
		return Err(e);
	}
	std::fs::rename(&tmp, dst).inspect_err(|_| {
		let _ = std::fs::remove_file(&tmp);
	})
}

fn walk_all(dir: &Path, out: &mut Vec<PathBuf>) {
	let Ok(rd) = std::fs::read_dir(dir) else { return };
	for e in rd.flatten() {
		let p = e.path();
		if p.is_dir() && e.file_name() == ORIG_DIR { continue }
		if p.is_dir() { walk_all(&p, out) } else { out.push(p) }
	}
}

/// Lists all files in the game archives and extracts the files matching the mask (models, textures and so on)
/// into `<project folder>/_extracted/<archive name>/<path in archive>` without conversion.
///
/// Список всех файлов в архивах игры + извлечение файлов по маске (модели, текстуры и т.д.)
/// в `<папка проекта>/_extracted/<имя архива>/<путь в архиве>` без преобразования.
fn extract_run(o: &Options, sink: &dyn Sink) -> Summary {
	if !o.game_dir.is_dir() {
		sink.log(&lformat!("Папка игры не найдена: {}", "Game folder not found: {}", o.game_dir.display()));
		return Summary { failed: 1, ..Summary::default() };
	}
	let _ = std::fs::create_dir_all(&o.proj_dir);
	let mut files = Vec::new();
	walk(&o.game_dir, &mut files);
	let mut list = String::from(tr("\u{FEFF}архив\tфайл\tразмер (байт)\r\n", "\u{FEFF}archive\tfile\tsize (bytes)\r\n"));
	let mut index: BTreeMap<String, Src> = BTreeMap::new();
	let mut n_arch = 0;
	for f in files {
		let rel = rel_str(&f, &o.game_dir);
		let lrel = rel.to_lowercase();
		if !lrel.ends_with(".pac") { continue }
		if !o.sources.is_empty() && !o.sources.iter().any(|s| same_file(s, &f)) { continue }
		match pac::Archive::open(&f) {
			Ok(mut a) => {
				n_arch += 1;
				a.label = rel[..rel.len() - 4].to_string();
				let a = Arc::new(a);
				for (i, e) in a.entries.iter().enumerate() {
					list.push_str(&format!("{rel}\t{}\t{}\r\n", e.name, e.size));
					index.entry(e.name.to_lowercase()).or_insert_with(|| Src::Packed(a.clone(), i));
				}
			}
			Err(e) => sink.log(&format!("⚠ {e}")),
		}
	}
	let lp = o.proj_dir.join(LIST_FILE);
	let _ = std::fs::write(&lp, list);
	sink.log(&lformat!("Архивов: {n_arch}, файлов в них: {}. Полный список: {}", "Archives: {n_arch}, files in them: {}. Full list: {}", index.len(), lp.display()));
	if o.mask.trim().is_empty() {
		sink.log(tr("Чтобы извлечь файлы, укажите маску, например: chr0000*  (или имя файла из списка).", "To extract files, give a mask, for example: chr0000*  (or a file name from the list)."));
		return Summary { failed: 1, ..Summary::default() };
	}
	let tasks: Vec<(String, Src)> = index
		.iter()
		.filter(|(v, _)| {
			let name = v.rsplit('/').next().unwrap_or(v);
			mask_match(&o.mask, &stem(v)) || mask_match(&o.mask, name)
		})
		.map(|(v, s)| (v.clone(), s.clone()))
		.collect();
	let total: u64 = tasks.iter().map(|(_, s)| match s { Src::Packed(a, i) => a.entries[*i].size, _ => 0 }).sum();
	sink.log(&lformat!("Подходит под маску: {} файлов, {:.1} МБ", "Matches the mask: {} files, {:.1} MB", tasks.len(), total as f64 / 1048576.0));
	if tasks.is_empty() {
		return Summary::default();
	}
	let root = o.proj_dir.join(EXTRACT_DIR);
	let s = run_parallel(&tasks, |t| t.0.clone(), |_| "", |_| String::new(), sink, |(v, src)| {
		let data = match src.read() { Ok(d) => d, Err(e) => return Outcome::Fail(e) };
		let dst = root.join(src.folder()).join(v);
		if let Some(p) = dst.parent() { let _ = std::fs::create_dir_all(p); }
		match std::fs::write(&dst, data) {
			Ok(()) => Outcome::Ok(None),
			Err(e) => Outcome::Fail(e.to_string()),
		}
	});
	sink.log(&lformat!("Файлы извлечены в {}", "Files extracted to {}", root.display()));
	report(sink, tr("извлечение", "extraction"), &s);
	s
}

/// How many files and bytes a decompile will touch (for a warning before a large job).
///
/// Сколько файлов и байт затронет декомпиляция (для предупреждения перед большим объёмом).
pub fn plan(o: &Options) -> (usize, u64) {
	struct Quiet;
	impl Sink for Quiet {
		fn log(&self, _: &str) {}
		fn progress(&self, _: usize, _: usize) {}
	}
	let index = index_game(o, &Quiet);
	let mut n = 0;
	let mut size = 0;
	for (v, src) in &index {
		let k = kind_of(v).unwrap_or(Kind::Other);
		if enabled(o, k) && mask_ok(o, v) {
			n += 1;
			size += if k == Kind::Texture { src.size() * 3 } else { src.size() };
		}
	}
	(n, size)
}

/// Free space on the disk of a folder (or of its nearest existing parent).
/// Space needed to rebuild archives: the new archives plus the temporary file kept next to them while they are written.
/// It holds only the changed files, so it is no larger than they are and no larger than the archives.
///
/// Свободное место на диске, где лежит папка (или ближайшая существующая родительская).
/// Место для пересборки архивов: новые архивы плюс временный файл, который на время их записи лежит рядом.
/// В нём только изменённые файлы, поэтому он не больше их самих и не больше архивов.
pub fn rebuild_space(archives: u64, edited: u64) -> u64 {
	let need = archives + edited.min(archives);
	need + (need >> 5)
}

pub fn free_space(path: &Path) -> Option<u64> {
	let mut p = path.to_path_buf();
	while !p.exists() {
		p = p.parent()?.to_path_buf();
	}
	#[cfg(windows)]
	{
		use std::os::windows::ffi::OsStrExt;
		let w: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
		let mut free: u64 = 0;
		let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
		if ok != 0 { Some(free) } else { None }
	}
	#[cfg(not(windows))]
	{
		let out = std::process::Command::new("df").arg("-k").arg(&p).output().ok()?;
		let s = String::from_utf8_lossy(&out.stdout);
		s.lines().nth(1)?.split_whitespace().nth(3)?.parse::<u64>().ok().map(|k| k * 1024)
	}
}

/// Game archive by the project folder label: "pac/steam/script_en" -> pac\steam\script_en.pac.
///
/// Архив игры по метке папки проекта: «pac/steam/script_en» -> pac\steam\script_en.pac.
fn game_archive(game_dir: &Path, label: &str) -> PathBuf {
	game_dir.join(format!("{label}.pac"))
}

pub(crate) fn disk_full(msg: &str) -> bool {
	msg.contains("os error 112") || msg.contains("os error 28") || msg.to_lowercase().contains("no space left")
}

/// How many of each kind were found.
///
/// Сколько чего найдено.
#[derive(Clone, Default, Debug)]
pub struct Counts {
	pub scenes: usize,
	pub scripts: usize,
	pub tables: usize,
	pub images: usize,
	pub fonts: usize,
	pub other: usize,
}

impl Counts {
	fn add(&mut self, name: &str) {
		let n = name.to_lowercase().replace('\\', "/");
		let scena = n.contains("/scena/") || n.starts_with("scena/");
		if n.ends_with(".dat") || n.ends_with(".json") {
			if scena { self.scenes += 1 } else { self.scripts += 1 }
		} else if n.ends_with(".tbl") || n.ends_with(".xlsx") {
			self.tables += 1
		} else if n.ends_with(".dds") || n.ends_with(".png") {
			self.images += 1
		} else if n.ends_with(".fnt") {
			self.fonts += 1
		} else {
			self.other += 1
		}
	}
	pub fn total(&self) -> usize {
		self.scenes + self.scripts + self.tables + self.images + self.fonts + self.other
	}
}

/// Item of the game folder: a .pac archive.
///
/// Пункт папки игры: архив .pac.
#[derive(Clone, Debug)]
pub struct ScanItem {
	/// key for Options::include: the path from the game folder in lowercase ("pac/steam/script_en.pac")
	///
	/// ключ для Options::include: путь от папки игры в нижнем регистре («pac/steam/script_en.pac»)
	pub key: String,
	/// how to show it: "script_en.pac"
	///
	/// как показывать: «script_en.pac»
	pub name: String,
	pub size: u64,
	/// approximate size after decompiling (as in the disk space warning: a texture in PNG is three times larger than .dds)
	///
	/// примерный размер после разборки (как в предупреждении о месте: текстура в PNG — втрое больше .dds)
	pub unpacked: u64,
	pub counts: Counts,
	/// the archive could not be opened
	///
	/// архив не открылся
	pub error: Option<String>,
}

fn scan_pac(p: &Path, key: String, name: String) -> ScanItem {
	let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
	let mut counts = Counts::default();
	let mut error = None;
	let mut unpacked = 0;
	match pac::Archive::open(p) {
		Ok(a) => {
			for e in &a.entries {
				counts.add(&e.name);
				unpacked += if e.name.to_lowercase().ends_with(".dds") { e.size * 3 } else { e.size };
			}
		}
		Err(e) => error = Some(e),
	}
	ScanItem { key, name, size, unpacked, counts, error }
}

/// What is in the game folder: the .pac archives in pac\steam (or in the folder itself if pac\steam was given).
///
/// Что есть в папке игры: архивы .pac в pac\steam (или в самой папке — указана сама pac\steam).
pub fn scan_game(dir: &Path) -> Vec<ScanItem> {
	let mut out = Vec::new();
	let steam = dir.join("pac").join("steam");
	let (from, prefix) = if steam.is_dir() { (steam, "pac/steam/") } else { (dir.to_path_buf(), "") };
	let mut v: Vec<PathBuf> = std::fs::read_dir(&from).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
	v.sort();
	for f in v {
		let fname = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
		if f.is_file() && fname.to_lowercase().ends_with(".pac") {
			out.push(scan_pac(&f, format!("{prefix}{}", fname.to_lowercase()), fname.clone()));
		}
	}
	out.extend(scan_loose(dir));
	out
}

fn scan_loose(dir: &Path) -> Vec<ScanItem> {
	let mut files = Vec::new();
	walk(dir, &mut files);
	let mut by: BTreeMap<String, ScanItem> = BTreeMap::new();
	for f in files {
		let rel = rel_str(&f, dir);
		let lrel = rel.to_lowercase();
		if lrel.ends_with(".pac") {
			continue;
		}
		let Some(sub) = loose_key(&lrel) else { continue };
		let wrap = &lrel[..lrel.len() - sub.len()];
		let segs: Vec<&str> = sub.split('/').collect();
		let n = if segs[0].starts_with("asset") { segs.iter().position(|s| *s == "image" || s.starts_with("image_")).map_or(1, |i| i + 1) } else { 1 };
		let key = format!("{wrap}{}", segs[..n.min(segs.len() - 1).max(1)].join("/"));
		let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
		let it = by.entry(key.clone()).or_insert_with(|| {
			let name = rel[..key.len()].replace('/', "\\");
			ScanItem { key, name, size: 0, unpacked: 0, counts: Counts::default(), error: None }
		});
		it.size += size;
		it.unpacked += if lrel.ends_with(".dds") { size * 3 } else { size };
		it.counts.add(&sub);
	}
	by.into_values().collect()
}

/// Project folder for the "What to build" window.
///
/// Папка проекта для окна «Что собрать».
#[derive(Clone, Debug)]
pub struct ProjItem {
	/// path prefix for Options::build_only (lowercase, "/" at the end)
	///
	/// начало пути для Options::build_only (нижний регистр, «/» на конце)
	pub key: String,
	/// how to show it: "pac\\steam\\script_en\\scena\\"
	///
	/// как показывать: «pac\\steam\\script_en\\scena\\»
	pub name: String,
	/// first folder inside the archive (scena, ani, asset…)
	///
	/// первая папка внутри архива (scena, ani, asset…)
	pub kind: String,
	pub counts: Counts,
	pub changed: usize,
	/// game archive the folder belongs to, and its size: rebuilding rewrites it whole
	///
	/// архив игры, в который входит папка, и его размер — пересборка переписывает его целиком
	pub archive: String,
	pub archive_size: u64,
}

/// What is in the project folder and how many files changed since decompiling (for a project by section, all its folders).
///
/// Что есть в папке проекта и сколько файлов изменено после декомпиляции (проект по разделам — все его папки).
pub fn scan_project(proj: &Path) -> Vec<ProjItem> {
	if !uses_sections(proj) {
		return scan_project_one(proj);
	}
	let mut out = if proj.join(ARCHIVES).is_file() || proj.join(MANIFEST).is_file() { scan_project_one(proj).into_iter().filter(|it| !SECTIONS.iter().any(|s| it.key.starts_with(&format!("{}/", s.to_lowercase())))).collect() } else { Vec::new() };
	for (rel, dir) in section_projects(proj) {
		let sub = item_name(&rel);
		for mut it in scan_project_one(&dir) {
			it.key = format!("{}/{}", rel.to_lowercase(), it.key);
			it.name = format!("{sub}\\{}", it.name);
			out.push(it);
		}
	}
	out
}

fn scan_project_one(proj: &Path) -> Vec<ProjItem> {
	let arch = load_kv(&proj.join(ARCHIVES));
	let labels: Vec<String> = arch.keys().cloned().collect();
	let manifest = Manifest::load(proj);
	let state = load_state(proj);
	let mut files = Vec::new();
	walk(proj, &mut files);
	let mut map: BTreeMap<String, ProjItem> = BTreeMap::new();
	for f in files {
		let pname = rel_str(&f, proj);
		let fname = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
		if fname.starts_with("~$") || fname.starts_with('.') || !pname.contains('/') { continue }
		let low = pname.to_lowercase();
		let label = labels.iter().filter(|l| low.starts_with(&format!("{}/", l.to_lowercase()))).max_by_key(|l| l.len());
		let (prefix_len, kind) = match label {
			Some(l) => {
				let rest = &pname[l.len() + 1..];
				match rest.split_once('/') {
					Some((first, _)) => (l.len() + 1 + first.len(), first.to_string()),
					None => (l.len(), l.rsplit('/').next().unwrap_or(l).to_string()),
				}
			}
			None => {
				let first = pname.split('/').next().unwrap_or("").to_string();
				(first.len(), first)
			}
		};
		let disp = &pname[..prefix_len];
		let key = format!("{}/", disp.to_lowercase());
		let changed = match state.get(&pname) {
			Some((_, sz, t)) if stamp(&f) == Some((*sz, *t)) => false,
			_ => match manifest.map.get(&pname) {
				Some(h) => std::fs::read(&f).map(|d| fnv(&d)).ok() != Some(*h),
				None => true,
			},
		};
		let e = map.entry(key.clone()).or_insert_with(|| ProjItem {
			key: key.clone(),
			name: format!("{}\\", disp.replace('/', "\\")),
			kind: kind.to_lowercase(),
			counts: Counts::default(),
			changed: 0,
			archive: label.cloned().unwrap_or_default(),
			archive_size: label.and_then(|l| arch.get(l)).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0),
		});
		e.counts.add(&pname);
		if changed {
			e.changed += 1;
		}
	}
	map.into_values().collect()
}

/// Passes the log on (to the window or the console) and keeps the lines, to save them to a file on errors.
///
/// Передаёт журнал дальше (в окно или консоль) и запоминает строки — чтобы при ошибках сохранить его в файл.
struct Recorder<'a> {
	inner: &'a dyn Sink,
	lines: std::sync::Mutex<Vec<String>>,
	times: std::sync::Mutex<Vec<(String, std::time::Duration)>>,
}

impl Sink for Recorder<'_> {
	fn log(&self, s: &str) {
		self.lines.lock().unwrap().push(s.to_string());
		self.inner.log(s)
	}
	fn progress(&self, done: usize, total: usize) {
		self.inner.progress(done, total)
	}
	fn cancelled(&self) -> bool {
		self.inner.cancelled()
	}
	fn current(&self, name: &str) {
		self.inner.current(name)
	}
	fn file_time(&self, name: &str, d: std::time::Duration) {
		self.times.lock().unwrap().push((name.to_string(), d));
		self.inner.file_time(name, d)
	}
	fn kind_done(&self, kind: &str) {
		self.inner.kind_done(kind)
	}
	fn plan(&self, key: &str, shown: &str, files: usize) {
		self.inner.plan(key, shown, files)
	}
	fn part_done(&self, key: &str) {
		self.inner.part_done(key)
	}
}

fn with_error_log(action: &str, o: &Options, sink: &dyn Sink, run: impl FnOnce(&dyn Sink) -> Summary) -> Summary {
	let _ = o;
	let rec = Recorder { inner: sink, lines: std::sync::Mutex::new(Vec::new()), times: std::sync::Mutex::new(Vec::new()) };
	let started = std::time::Instant::now();
	let s = run(&rec);
	let lines = rec.lines.into_inner().unwrap_or_default();
	let times = rec.times.into_inner().unwrap_or_default();
	let force = s.failed > 0 || !s.check.is_empty();
	let _ = crate::error_log::append_run("LiberlTool", action, super::game::current().name(), &lines, &times, started.elapsed());
	if let Some(p) = crate::error_log::save("LiberlTool", action, super::game::current().name(), &lines, force) {
		sink.log(&lformat!("Журнал с ошибками и предупреждениями: {}", "Log with errors and warnings: {}", p.display()));
	}
	s
}


/// After decompiling, removes empty section folders: the By section step creates all of them in advance (that is how
/// decompiling knows to sort by section), while the files go into one or two. Folders with files are left alone.
///
/// После разборки — убрать пустые папки разделов: шаг «По разделам» создаёт их все заранее (по ним разборка
/// понимает, что раскладывать по разделам), а файлы ложатся в одну-две. С файлами — не трогаются.
fn drop_empty_sections(proj: &Path) {
	for s in SECTIONS {
		let _ = std::fs::remove_dir(proj.join(s));
	}
}
fn mod_file(lrel: &str) -> bool {
	let ext = lrel.rsplit_once('.').map_or("", |x| x.1);
	matches!(ext, "dll" | "asi" | "ini") && !lrel.split('/').any(|s| s.starts_with('.') || s.starts_with('_'))
}

fn mod_files(dir: &Path) -> Vec<(PathBuf, String)> {
	let is_game = std::fs::read_dir(dir).map(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))).unwrap_or(true);
	if is_game {
		return Vec::new();
	}
	let mut v = Vec::new();
	walk_all(dir, &mut v);
	v.into_iter().map(|f| { let r = rel_str(&f, dir); (f, r) }).filter(|(_, r)| mod_file(&r.to_lowercase())).collect()
}

fn copy_files(files: &[(PathBuf, String)], to: &Path, sink: &dyn Sink) -> usize {
	let mut n = 0;
	for (f, rel) in files {
		let dst = to.join(rel.split('/').collect::<PathBuf>());
		if same_file(f, &dst) {
			continue;
		}
		let _ = std::fs::create_dir_all(dst.parent().unwrap_or(to));
		match std::fs::copy(f, &dst) {
			Ok(_) => n += 1,
			Err(e) => sink.log(&format!("⚠ {}: {e}", dst.display())),
		}
	}
	n
}

/// Decompile, with a run log.
///
/// Декомпиляция (с журналом запуска).
pub fn decompile(o: &Options, sink: &dyn Sink) -> Summary {
	let r = with_error_log(tr("разборка", "decompile"), o, sink, |s| {
		let r = decompile_run(o, s);
		if o.sources.is_empty() && !s.cancelled() {
			let files = mod_files(&o.game_dir);
			if !files.is_empty() {
				let n = copy_files(&files, &o.proj_dir.join(MOD_DIR), s);
				s.log(&lformat!("Файлы русификатора ({n}: {}) скопированы как есть в «{MOD_DIR}» — при сборке лягут обратно рядом с собранным", "Translation patch files ({n}: {}) copied as they are to \"{MOD_DIR}\": the build puts them back next to the output", files.iter().map(|x| x.1.replace('/', "\\")).collect::<Vec<_>>().join(", ")));
			}
		}
		r
	});
	drop_empty_sections(&o.proj_dir);
	r
}

/// Build, with a run log.
///
/// Сборка (с журналом запуска).
pub fn compile(o: &Options, sink: &dyn Sink) -> Summary {
	with_error_log(tr("сборка", "build"), o, sink, |s| {
		let r = compile_run(o, s);
		let md = o.proj_dir.join(MOD_DIR);
		if md.is_dir() && !s.cancelled() {
			let mut v = Vec::new();
			walk_all(&md, &mut v);
			let files: Vec<(PathBuf, String)> = v.into_iter().map(|f| { let r = rel_str(&f, &md); (f, r) }).collect();
			let n = copy_files(&files, &o.out_dir, s);
			s.log(&lformat!("Файлы русификатора: {n} скопировано в {} (положите их в папку игры вместе с архивами)", "Translation patch files: {n} copied to {} (put them in the game folder together with the archives)", o.out_dir.display()));
		}
		r
	})
}

/// Extracts files from the archives as they are, with a run log.
///
/// Извлечение файлов из архивов как есть (с журналом запуска).
pub fn extract(o: &Options, sink: &dyn Sink) -> Summary {
	let r = with_error_log(tr("извлечение", "extraction"), o, sink, |s| extract_run(o, s));
	drop_empty_sections(&o.proj_dir);
	r
}
