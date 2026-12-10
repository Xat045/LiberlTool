#![allow(dead_code)]
//! Window of LiberlCompare: the Compare and Checks tabs.
//!
//! Окно Сверки Sky (LiberlCompare): вкладки «Сверка» и «Проверки».

#[allow(unused_imports)]
use liberl_tool::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use liberl_tool::lang::tr;

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::gui_common::*;
use liberl_tool::liberl::checks;
use liberl_tool::liberl::compare::{self, Data};
use std::collections::{HashMap, HashSet};

const TITLE_LIBERL: &str = concat!("Translation compare (LiberlCompare) ", env!("VER_LIBERLCOMPARE"), env!("VER_SUFFIX"), " — Trails in the Sky 1st Chapter / 2nd Chapter");
const TITLE_LIBERL_EN: &str = concat!("Translation compare (LiberlCompare) ", env!("VER_LIBERLCOMPARE"), env!("VER_SUFFIX"), " — Trails in the Sky 1st Chapter / 2nd Chapter");

/// File with the "Not an error" list.
///
/// Список «Не ошибка».
fn ign_file() -> PathBuf {
	let name = "LiberlCompare_hidden.txt";
	let new = cache_dir().join(name);
	let olds = vec![exe_dir().join(name)];
	for old in olds {
		if old.is_file() && !new.is_file() {
			let _ = std::fs::create_dir_all(cache_dir());
			if std::fs::rename(&old, &new).is_err() && std::fs::copy(&old, &new).is_ok() {
				let _ = std::fs::remove_file(&old);
			}
		}
	}
	new
}

/// Cache folder next to the program (it also holds the "Not an error" list, which Shift+Load does not delete).
///
/// Папка кэша рядом с программой (там же список «Не ошибка» — Shift+«Загрузить» его не удаляет).
fn cache_dir() -> PathBuf {
	exe_dir().join("LiberlCompare_cache")
}

const LIMIT: usize = 5000;

/// Reads a dictionary file: .dat (encrypted dictionary sheets), .json or .txt.
///
/// Словарь из файла: .dat (зашифрованные вкладки справочника .xlsx), .json или .txt.
pub fn read_dict(path: &std::path::Path) -> Result<Vec<compare::DictEntry>, String> {
	if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dat")) {
		return compare::load_dict(path);
	}
	let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
	let books = crate::liberl_buttons::pack::parse(&raw).ok_or_else(|| trf!("{}: файл повреждён или это не словарь", "{}: the file is damaged or is not a dictionary", path.display()))?;
	let mut names: Vec<&String> = books.keys().collect();
	names.sort();
	compare::dict_from_books(names.into_iter().map(|n| (n.as_str(), books[n].as_slice())))
}

#[derive(Default)]
struct Loading {
	done: AtomicUsize,
	total: AtomicUsize,
	finished: AtomicBool,
	result: Mutex<Option<(Data, checks::Report)>>,
}

/// clamp that does not panic when the window is so small that min > max (a minimized window and so on).
///
/// clamp, который не падает, если окно сжато так, что min > max (свёрнутое окно и т. п.).
fn clamp_safe(v: f32, min: f32, max: f32) -> f32 {
	v.min(max).max(min)
}

/// Portraits in data.dat: an atlas "Sky-1/portraits.png" (CELL×CELL cells, CELL_COLS per row), "…/portraits.tsv"
/// (character ID, cell) and "…/active_voice.tsv" (t_active_voice record, speaker ID).
/// Size of a portrait in a table row.
///
/// Портреты в «data.dat»: атлас «Sky-1/portraits.png» (клетки CELL×CELL, по CELL_COLS в ряд), «…/portraits.tsv»
/// (ID персонажа, клетка) и «…/active_voice.tsv» (запись t_active_voice, ID говорящего).
/// Сторона портрета в строке таблицы.
const FACE: f32 = 64.0;
const CELL: u32 = 96;
const CELL_COLS: u32 = 16;

/// Portrait tables of the game (read once).
///
/// Sky: таблицы портретов игры (читаются один раз).
struct CalTables {
	/// character ID -> atlas cell
	///
	/// ID персонажа -> клетка атласа
	cells: HashMap<u32, u32>,
	/// t_active_voice record -> speaker ID
	///
	/// запись t_active_voice -> ID говорящего
	voice: HashMap<u32, u32>,
	/// ID from character_models -> (model, name)
	///
	/// ID из character_models -> (модель, имя)
	names: HashMap<u32, (String, String)>,
	/// model -> ID (only models that have their own ID in character_models)
	///
	/// модель -> ID (только модели, у которых в character_models есть свой ID)
	model_id: HashMap<String, u32>,
	/// model -> (atlas cell if there is a portrait; name)
	///
	/// модель -> (клетка атласа, если портрет есть; имя)
	models: HashMap<String, (Option<u32>, String)>,
	/// NPC talk function -> NPC ID (talk.tsv from the t_npc tables): "c0000|tk_harry"; "|tk_harry" if a function with
	/// this name belongs to one NPC on all maps
	///
	/// функция разговора NPC -> ID NPC (talk.tsv из таблиц t_npc): «c0000|tk_harry»; «|tk_harry» — если функция
	/// с таким именем во всех картах у одного NPC
	talk: HashMap<String, u32>,
}

fn cal_tables(dir: &'static str) -> &'static CalTables {
	static T: std::sync::OnceLock<std::sync::Mutex<HashMap<&'static str, &'static CalTables>>> = std::sync::OnceLock::new();
	let mut m = T.get_or_init(Default::default).lock().unwrap();
	m.entry(dir).or_insert_with(|| {
		let text = |f: &str| crate::liberl_buttons::pack::get(&format!("{dir}/{f}")).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
		let mut names = HashMap::new();
		let mut model_id = HashMap::new();
		for l in text("names.tsv").lines() {
			let c: Vec<&str> = l.split('\t').collect();
			if let (3, Ok(id)) = (c.len(), c[0].parse::<u32>()) {
				model_id.entry(c[1].to_string()).or_insert(id);
				names.insert(id, (c[1].to_string(), c[2].to_string()));
			}
		}
		let mut models = HashMap::new();
		for l in text("models.tsv").lines() {
			let c: Vec<&str> = l.split('\t').collect();
			if c.len() == 4 {
				models.insert(c[0].to_string(), (c[1].parse().ok(), c[3].to_string()));
			}
		}
		let mut talk = HashMap::new();
		let mut by_func: HashMap<String, Option<u32>> = HashMap::new();
		for l in text("talk.tsv").lines() {
			let c: Vec<&str> = l.split('\t').collect();
			if let (3, Ok(id)) = (c.len(), c[2].parse::<u32>()) {
				talk.entry(format!("{}|{}", c[0], c[1])).or_insert(id);
				let e = by_func.entry(c[1].to_string()).or_insert(Some(id));
				if *e != Some(id) {
					*e = None;
				}
			}
		}
		for (f, id) in by_func {
			if let Some(id) = id {
				talk.insert(format!("|{f}"), id);
			}
		}
		Box::leak(Box::new(CalTables { cells: compare::number_pairs(&text("portraits.tsv")), voice: compare::number_pairs(&text("active_voice.tsv")), names, model_id, models, talk }))
	})
}

/// Speaker model set by the scene: for a character from character_models only one set in the same function
/// (a costume for one event); for an actor the scene creates by itself, also earlier in the file.
///
/// Модель говорящего, которую задала сцена: у персонажа из character_models — только заданная в этой же функции
/// (костюм на одно событие), у актёра, которого сцена создаёт сама, — и раньше в файле.
fn row_skin<'a>(t: &CalTables, pair: &'a compare::Pair) -> Option<&'a str> {
	let known = pair.who.is_some_and(|id| t.names.contains_key(&id));
	match pair.skin.strip_prefix('~') {
		Some(_) if known => None,
		Some(m) => Some(m),
		None => (!pair.skin.is_empty()).then_some(pair.skin.as_str()),
	}
}

/// Layout of a table row (recomputed when the column widths, the search or the theme change).
///
/// Разметка строки таблицы (пересчитывается при смене ширины колонок, поиска, темы).
struct RowLayout {
	h: f32,
	en: Arc<egui::Galley>,
	ru: Arc<egui::Galley>,
	ok: u8,
	/// icons in the Russian text: (character position in ru, how many character places, code)
	///
	/// значки в русском тексте: (позиция символа в ru, сколько символов-мест, код)
	ru_icons: Vec<(usize, usize, u32)>,
	en_icons: Vec<(usize, usize, u32)>,
}

#[derive(Clone)]
struct Inline {
	row: usize,
	col: usize,
	text: String,
}

fn plural(n: usize, one: &str, few: &str, many: &str) -> String {
	let (m10, m100) = (n % 10, n % 100);
	let w = if ui_en() { if n == 1 { one } else { many } } else if m10 == 1 && m100 != 11 { one } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) { few } else { many };
	format!("{} {w}", group(n))
}

/// 116753 -> "116 753"
///
/// 116753 -> «116 753»
fn group(n: usize) -> String {
	let s = n.to_string();
	let mut out = String::new();
	for (i, c) in s.chars().enumerate() {
		if i > 0 && (s.len() - i).is_multiple_of(3) {
			out.push('\u{202f}');
		}
		out.push(c);
	}
	out
}

pub struct App {
	pub pal: Pal,
	settings: Settings,
	en: String,
	ru: String,
	dict_path: PathBuf,
	dict_mtime: Option<std::time::SystemTime>,
	dict: Vec<compare::DictEntry>,
	dict_err: Option<String>,
	data: Option<Data>,
	loading: Option<Arc<Loading>>,
	load_status: String,
	load_live: Option<(String, LangText)>,
	load_warn: usize,

	search: String,
	query: String,
	whole: bool,
	show_codes: bool,
	/// match case in the search
	///
	/// учитывать регистр букв в поиске
	case: bool,
	mark_ok: bool,
	file_sel: usize,
	file_items: Vec<String>,

	rows: Vec<usize>,
	total: usize,
	found: Option<LangText>,
	chip: Option<LangText>,
	searched: bool,

	layouts: Vec<Option<RowLayout>>,
	layout_key: (u32, u32, bool, u32),
	/// text scale of the Compare table (Ctrl+wheel, Ctrl+plus/minus, Ctrl+0), 0.7–2.0
	///
	/// масштаб текста таблицы «Сверки» (Ctrl+колёсико, Ctrl+плюс/минус, Ctrl+0), 0.7–2.0
	zoom: f32,
	layout_next: usize,
	terms: (Vec<String>, Vec<String>, Vec<String>),

	col_file: f32,
	col_split: f32,
	selected: Option<usize>,
	click_col: usize,
	inline: Option<Inline>,
	/// portraits: the game's face package by code and the already loaded pictures ((package, code) → texture)
	///
	/// портреты: пакет лиц игры по кодам и уже загруженные картинки ((пакет, код) → текстура)
	face_idx: HashMap<&'static str, HashMap<u32, &'static [u8]>>,
	face_tex: HashMap<(&'static str, u32), Option<egui::TextureHandle>>,
	name_pairs: std::cell::RefCell<(usize, HashMap<u32, Vec<(String, String, usize)>>)>,
	/// portrait atlas of each game (decoded once)
	///
	/// Sky: атлас портретов каждой игры (раскодирован один раз)
	atlas: HashMap<&'static str, Option<image::RgbaImage>>,
	/// the Characters window
	///
	/// окно «Персонажи»
	chars: Chars,
	/// speaker portraits in the File column (a checkbox in the Icons window)
	///
	/// портреты говорящих в столбце «Файл» (галочка в окне «Значки»)
	show_faces: bool,
	/// Checks: the expanded group of identical errors (section, "what is wrong")
	///
	/// «Проверки»: раскрытая группа одинаковых ошибок (раздел, «что не так»)
	open_group: Option<(usize, String)>,
	/// where you were, saved on exit and restored on the next start: the top visible row of the Compare table, the scroll
	/// of the Checks list, the row (selected?, file, number) after loading
	///
	/// где вы были — сохраняется при выходе, восстанавливается при следующем запуске:
	/// верхняя видимая строка таблицы «Сверки», прокрутка списка «Проверок», строка (выделенная?, файл, номер) после загрузки
	top_row: usize,
	/// how far the top visible row is already scrolled (points)
	///
	/// насколько верхняя видимая строка уже прокручена (точек)
	top_off: f32,
	/// after a change of column widths or scale: this row stays on top while the rows above it are laid out again
	///
	/// после смены ширины столбцов или масштаба: эта строка держится сверху, пока строки над ней размечаются заново
	anchor: Option<(usize, f32)>,
	checks_off: f32,
	restore_row: Option<(bool, String, String)>,
	/// first load after start: open this file
	///
	/// первая загрузка после запуска: открыть этот файл
	restore_file: Option<String>,
	/// Search was clicked during loading; the search runs when the files are loaded
	///
	/// «Найти» нажали во время загрузки — поиск выполнится, когда файлы загрузятся
	search_pending: bool,
	menu: Option<(usize, Pos2)>,
	/// right-click menu of a Checks finding: (pair, where)
	///
	/// меню находки «Проверок» по правому щелчку: (пара, где)
	check_menu: Option<(usize, Pos2)>,
	flash: Option<(String, Instant)>,
	dialog: Dialog<()>,
	/// load only the folder that was found (the other one is set but missing): the Yes answer to the question
	///
	/// загрузить только найденную папку (вторая указана, но её нет) — ответ «Да» в вопросе
	one_side: bool,
	/// languages in the column's folder (LANGS codes); with more than one, the column header has language buttons
	///
	/// языки в папке колонки (коды LANGS); больше одного — в заголовке колонки кнопки языков
	col_langs: [Vec<&'static str>; 2],
	/// language name of the column for the header; empty if not loaded yet
	///
	/// название языка колонки для заголовка; пусто — ещё не загружено
	col_lang: [&'static str; 2],
	scroll_top: bool,
	fullscreen: bool,
	/// 0 Compare, 1 Checks
	///
	/// 0 — сверка, 1 — проверки
	page: usize,
	report: Option<checks::Report>,
	cat: usize,
	/// which file types to show: json, xlsx
	///
	/// какие типы файлов показывать: json, xlsx
	kinds: [bool; 2],
	hidden_open: bool,
	/// middle-button scrolling as in a browser: the point where it was pressed
	///
	/// прокрутка колёсиком, как в браузере: точка, где нажали
	auto_anchor: Option<Pos2>,
	/// when the middle button was pressed (so "hold, move, release" stops too)
	///
	/// когда нажали колёсико (чтобы «зажал — повёл — отпустил» тоже останавливало)
	auto_since: Option<Instant>,
	opt_btn_w: f32,
	/// scroll thumbs: the new position after dragging
	///
	/// ползунки: новое положение после перетаскивания
	bar_set: std::collections::HashMap<&'static str, f32>,
	ignored: HashSet<String>,
	scroll_to: Option<usize>,
	/// Checks rows without hidden ones, computed once after a check or a change of the hidden list
	///
	/// строки «Проверок» без скрытых — считаются один раз после проверки или изменения «Скрытых»
	rows_cache: Option<std::rc::Rc<Vec<Row>>>,
	/// all Checks rows including hidden ones, for the Hidden window
	///
	/// все строки «Проверок» вместе со скрытыми — для окна «Скрытые»
	rows_all_cache: Option<std::rc::Rc<Vec<Row>>>,
	rows_en: bool,
	/// files from different games: show anyway ("Show anyway" was clicked; reset on a new load)
	///
	/// файлы из разных игр — показать всё равно (нажато «Всё равно показать»; сбрасывается при новой загрузке)
	game_ok: bool,
	/// dropping a folder: left of this point it goes to the original, right of it to the translation
	///
	/// перетаскивание папки: левее этой точки — «Английские файлы», правее — «Русские»
	drop_split: f32,
	/// <I…> icons in the Russian text
	///
	/// значки <I…> в русском тексте
	btn: crate::liberl_buttons::Buttons,

	/// icon from another field of the same record (not used for Sky)
	///
	/// значок из соседнего поля записи (у Sky не используется)
	ui_extra: std::collections::HashMap<usize, u32>,
	btn_open: bool,
	btn_sel: Option<u32>,
	btn_codes: Option<std::collections::BTreeMap<u32, (usize, String)>>,
	/// codes {17}{ID} / {21}{ID}: (kind, ID) -> row with the item or craft name
	///
	/// коды {17}{ID} / {21}{ID}: (вид, ID) -> строка с названием предмета или ремесла
	code_names: std::collections::HashMap<(u8, u32), usize>,
}

impl App {
	pub fn new(cc: &eframe::CreationContext) -> App {
		setup_fonts(&cc.egui_ctx);
		set_dialog_owner(cc);
		egui_extras::install_image_loaders(&cc.egui_ctx);
		let st = Settings::load("LiberlCompare.ini", "LiberlCompare");
		load_ui_lang(st.get("lang"));
		let pal = Pal::get(st.get("dark") == Some("1"));
		apply_visuals(&cc.egui_ctx, &pal);

		let mut app = App {
			pal,
			en: st.get_or("english", "").to_string(),
			ru: st.get_or("russian", "").to_string(),
			dict_path: PathBuf::new(),
			dict_mtime: None,
			dict: Vec::new(),
			dict_err: None,
			data: None,
			loading: None,
			load_status: String::new(),
			load_live: None,
			load_warn: 0,
			search: String::new(),
			query: String::new(),
			whole: st.get("whole") == Some("1"),
			show_codes: st.get("codes") == Some("1"),
			case: st.get("case") == Some("1"),
			mark_ok: st.get("dictok") == Some("1"),
			file_sel: 0,
			file_items: vec![tr("(все найденные — через поиск)", "(all found — via search)").into()],
			rows: Vec::new(),
			total: 0,
			found: None,
			chip: None,
			searched: false,
			layouts: Vec::new(),
			layout_key: (0, 0, false, 0),
			zoom: 1.0,
			layout_next: 0,
			terms: Default::default(),
			col_file: 170.0,
			col_split: 0.5,
			selected: None,
			click_col: 2,
			inline: None,
			face_idx: HashMap::new(),
			face_tex: HashMap::new(),
			name_pairs: Default::default(),
			atlas: HashMap::new(),
			chars: Chars::default(),
			show_faces: st.get("faces") != Some("0"),
			open_group: None,
			top_row: 0,
			top_off: 0.0,
			anchor: None,
			checks_off: 0.0,
			restore_row: None,
			restore_file: None,
			search_pending: false,
			menu: None,
			check_menu: None,
			flash: None,
			dialog: Dialog::None,
			one_side: false,
			col_langs: [Vec::new(), Vec::new()],
			col_lang: ["", ""],
			scroll_top: false,
			fullscreen: false,
			page: 0,
			report: None,
			cat: 0,
			kinds: [true; 2],
			hidden_open: false,
			auto_anchor: None,
			auto_since: None,
			opt_btn_w: 0.0,
			bar_set: Default::default(),
			ignored: read_set(&ign_file(), false),
			scroll_to: None,
			rows_cache: None,
			rows_all_cache: None,
			rows_en: ui_en(),
			game_ok: false,
			drop_split: f32::MAX,
			ui_extra: Default::default(),
			btn: crate::liberl_buttons::Buttons::new(st.get("btn_on") == Some("1"), st.get("btn_dev").and_then(|v| v.parse().ok()).unwrap_or(0), st.get_or("btn_dir", "").to_string()),
			btn_open: false,
			btn_sel: None,
			btn_codes: None,
			code_names: Default::default(),
			settings: st,
		};
		let dp = app.settings.get_or("dict", "").to_string();
		if !dp.is_empty() {
			app.load_dict(&PathBuf::from(dp), false);
		}
		app.search = app.settings.get_or("last_search", "").to_string();
		app.zoom = app.settings.get("zoom").and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0).clamp(0.7, 2.0);
		cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
		app.page = app.settings.get("last_page").and_then(|v| v.parse().ok()).unwrap_or(0).min(1);
		app.cat = app.settings.get("last_cat").and_then(|v| v.parse().ok()).unwrap_or(0).min(checks::CATS.len() - 1);
		app.open_group = app.settings.get("last_group").filter(|g| !g.is_empty()).map(|g| (app.cat, g.to_string()));
		if let Some(o) = app.settings.get("last_checks_scroll").and_then(|v| v.parse::<f32>().ok()) {
			app.bar_set.insert("items", o);
		}
		app.restore_row = app.settings.get("last_row").and_then(|v| {
			let mut it = v.splitn(3, '|');
			Some((it.next()? == "sel", it.next()?.to_string(), it.next()?.to_string()))
		});
		if app.btn.on {
			app.btn.ensure_loaded();
		}
		if app.can_load() {
			app.start_load(&cc.egui_ctx);
		}
		app
	}

	/// Folder of the English files.
	///
	/// Папка английских файлов.
	pub fn en_path(&self) -> PathBuf {
		self.en_dir()
	}

	fn en_dir(&self) -> PathBuf {
		PathBuf::from(self.en.trim())
	}
	/// Loading is possible: both folders exist, or one exists and the other field is empty (that column stays empty).
	///
	/// Можно загружать: обе папки есть, или есть одна, а поле второй пустое (второй столбец будет пустым).
	fn can_load(&self) -> bool {
		let (en, ru) = (self.en_dir().is_dir(), self.ru_dir().is_dir());
		(en && (ru || self.ru.trim().is_empty())) || (ru && self.en.trim().is_empty())
	}
	pub fn ru_dir(&self) -> PathBuf {
		PathBuf::from(self.ru.trim())
	}

	fn save_settings(&mut self) {
		let st = &mut self.settings;
		st.set("english", &self.en);
		st.set("russian", &self.ru);
		st.set("whole", if self.whole { "1" } else { "0" });
		st.set("codes", if self.show_codes { "1" } else { "0" });
		st.set("faces", if self.show_faces { "1" } else { "0" });
		st.set("dictok", if self.mark_ok { "1" } else { "0" });
		st.set("dark", if self.pal.dark { "1" } else { "0" });
		st.set("lang", ui_lang());
		st.set("case", if self.case { "1" } else { "0" });
		st.set("dict", &self.dict_path.to_string_lossy());
		st.set("btn_on", if self.btn.on { "1" } else { "0" });
		st.set("btn_dev", &self.btn.device.to_string());
		st.set("btn_dir", &self.btn.game_dir);
		st.set("last_search", self.search.trim());
		st.set("zoom", &format!("{:.1}", self.zoom));
		st.set("last_page", &self.page.to_string());
		st.set("last_cat", &self.cat.to_string());
		st.set("last_group", self.open_group.as_ref().filter(|(c, _)| *c == self.cat).map(|(_, g)| g.as_str()).unwrap_or(""));
		st.set("last_checks_scroll", &format!("{:.0}", self.checks_off));
		let row = self.selected.map(|i| (true, i)).or_else(|| (!self.rows.is_empty()).then_some((false, self.top_row)));
		let last = match (row, self.data.as_ref()) {
			(Some((sel, i)), Some(d)) => self.rows.get(i).map(|&k| format!("{}|{}|{}", if sel { "sel" } else { "top" }, d.pairs[k].file, d.pairs[k].id)).unwrap_or_default(),
			_ => String::new(),
		};
		st.set("last_row", &last);
		let file = match (self.file_sel, self.data.as_ref()) {
			(n, Some(d)) if n > 0 => d.files.keys().nth(n - 1).cloned().unwrap_or_default(),
			_ => String::new(),
		};
		st.set("last_file", &file);
		st.save();
	}

	/// Forgets the language chosen for a column (the folder was set again).
	///
	/// Забыть, какой язык выбран для колонки (папку указали заново).
	fn reset_lang(&mut self, right: bool) {
		self.settings.set(lang_key(right), "");
	}

	fn flash(&mut self, s: &str) {
		self.flash = Some((s.to_string(), Instant::now()));
	}

	fn start_load(&mut self, ctx: &egui::Context) {
		if self.loading.is_some() {
			return;
		}
		let (mut en, mut ru) = (self.en_dir(), self.ru_dir());
		let (mut en_empty, mut ru_empty) = (self.en.trim().is_empty(), self.ru.trim().is_empty());
		if std::mem::take(&mut self.one_side) {
			en_empty |= !en.is_dir();
			ru_empty |= !ru.is_dir();
		} else if en.is_dir() != ru.is_dir() && !en_empty && !ru_empty {
			let (gone, side, have, hs) = if en.is_dir() { (self.ru.trim(), tr("справа", "right"), self.en.trim(), tr("левую", "left")) } else { (self.en.trim(), tr("слева", "left"), self.ru.trim(), tr("правую", "right")) };
			self.dialog = Dialog::Ask(trf!("Папка {side} не найдена:\n{gone}\n\nДиск отключён или папки больше нет. Загрузить только {hs} папку?\n{have}", "The folder on the {side} was not found:\n{gone}\n\nThe drive is disconnected or the folder no longer exists. Load only the {hs} folder?\n{have}"), ());
			return;
		}
		if (en.is_dir() && ru_empty) || (ru.is_dir() && en_empty) {
			let none = cache_dir().join("_empty");
			let _ = std::fs::create_dir_all(&none);
			if en_empty {
				en = none;
			} else {
				ru = none;
			}
		}
		if !en.is_dir() || !ru.is_dir() {
			self.dialog = Dialog::Info(tr("Укажите папку слева, справа или обе — английские или русские файлы (папка игры с архивами .pac, проект LiberlTool или русификатор); с одной папкой второй столбец будет пустым.", "Set a folder on the left, on the right or both — English or Russian files (the game folder with .pac archives, a LiberlTool project or a translation patch); with one folder the second column will be empty.").into());
			return;
		}
		for right in [false, true] {
			let (dir, path) = if right { (&ru, self.ru.trim().to_string()) } else { (&en, self.en.trim().to_string()) };
			let langs = compare::languages(dir);
			let saved = self.settings.get(lang_key(right)).and_then(|v| v.rsplit_once('|')).filter(|(p, _)| p.eq_ignore_ascii_case(&path)).map(|(_, l)| l.to_string());
			let same = right && self.ru.trim().eq_ignore_ascii_case(self.en.trim());
			let default = if same && langs.contains(&"jp") { "jp" } else if langs.contains(&"en") || langs.is_empty() { "en" } else { langs[0] };
			let pick = saved.and_then(|s| langs.iter().copied().find(|l| *l == s)).unwrap_or(default);
			compare::set_prefer(right, pick);
			self.col_langs[right as usize] = langs;
		}
		self.save_settings();
		let l = Arc::new(Loading::default());
		self.loading = Some(l.clone());
		let ctx = ctx.clone();
		let no_cache = ctx.input(|i| i.modifiers.shift);
		let cache_dir = cache_dir();
		if no_cache {
			let keep = ign_file();
			for e in std::fs::read_dir(&cache_dir).into_iter().flatten().flatten() {
				let p = e.path();
				if p == keep {
					continue;
				}
				let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
			}
		}
		std::thread::spawn(move || {
			let lp = l.clone();
			let c2 = ctx.clone();
			let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
				let d = compare::load_cached(&en, &ru, &|d, t| {
					lp.done.store(d, Ordering::SeqCst);
					lp.total.store(t, Ordering::SeqCst);
					if d % 20 == 0 || d == t {
						c2.request_repaint();
					}
				}, Some(&cache_dir));
				let r = checks::run(&d);
				(d, r)
			}))
			.unwrap_or_else(|e| {
				let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
				let d = Data { warnings: vec![trf!("загрузка прервана внутренней ошибкой: {msg}", "loading was interrupted by an internal error: {msg}")], ..Default::default() };
				let r = checks::run(&d);
				(d, r)
			});
			*l.result.lock().unwrap() = Some(res);
			l.finished.store(true, Ordering::SeqCst);
			ctx.request_repaint();
		});
	}

	fn poll_load(&mut self) {
		let Some(l) = self.loading.clone() else { return };
		if !l.finished.load(Ordering::SeqCst) {
			return;
		}
		self.loading = None;
		self.search_pending = false;
		let (d, report) = l.result.lock().unwrap().take().unwrap_or_default();
		self.col_lang = [self.lang_title(&d, false), self.lang_title(&d, true)];
		self.file_items = vec![tr("(все найденные — через поиск)", "(all found — via search)").to_string()];
		self.file_items.extend(d.files.iter().map(|(k, (a, b))| format!("{k}   ({})", b - a)));
		self.file_sel = 0;
		self.load_warn = d.warnings.len();
		self.load_status = if d.pairs.is_empty() {
			tr("ничего не найдено — укажите папку игры или проекта LiberlTool", "nothing found — set the game folder or a LiberlTool project").into()
		} else {
			format!("{} · {}", plural(d.files.len(), tr("файл", "file"), tr("файла", "files"), tr("файлов", "files")), plural(d.pairs.len(), tr("строка", "line"), tr("строки", "lines"), tr("строк", "lines")))
		};
		let (nf, np) = (d.files.len(), d.pairs.len());
		self.load_live = Some((self.load_status.clone(), lang_text(move || {
			if np == 0 {
				tr("ничего не найдено — укажите папку игры или проекта LiberlTool", "nothing found — set the game folder or a LiberlTool project").into()
			} else {
				format!("{} · {}", plural(nf, tr("файл", "file"), tr("файла", "files"), tr("файлов", "files")), plural(np, tr("строка", "line"), tr("строки", "lines"), tr("строк", "lines")))
			}
		})));
		for w in &d.warnings {
			eprintln!("{w}");
		}
		self.ui_extra = Default::default();
		self.code_names = code_names(&d);
		self.data = Some(d);
		self.report = Some(report);
		self.rows_cache = None;
		self.rows_all_cache = None;
		self.game_ok = false;
		self.btn_codes = None;
		self.rows.clear();
		self.selected = None;
		self.inline = None;
		self.menu = None;
		self.scroll_to = None;
		self.searched = false;
		self.found = None;
		self.chip = None;
		self.chars.list_for = (usize::MAX, "");
		self.chars_build();
		self.reset_layouts();
		if !self.search.trim().is_empty() {
			self.do_search();
		}
		if let (Some(f), Some(d)) = (self.restore_file.take(), self.data.as_ref())
			&& let Some(n) = d.files.keys().position(|k| *k == f) {
				self.file_sel = n + 1;
				self.show_file();
			}
		self.apply_restore_row();
	}

	/// Returns to the remembered line (file and ID) if it is among the shown ones; otherwise the remembered line waits
	/// for the next list (a character's lines are built after loading).
	///
	/// Вернуться к запомненной строке (файл и ID), если она есть среди показанных; иначе запомненное ждёт
	/// следующего списка (реплики персонажа строятся уже после загрузки).
	fn apply_restore_row(&mut self) {
		let (Some((sel, f, id)), Some(d)) = (self.restore_row.as_ref(), self.data.as_ref()) else { return };
		if let Some(i) = self.rows.iter().position(|&k| d.pairs[k].file == *f && d.pairs[k].id == *id) {
			self.scroll_to = Some(i);
			if *sel {
				self.selected = Some(i);
			}
			self.restore_row = None;
		}
	}

	/// Column title: Russian text (by its characters) is "Russian"; a folder with one language shows its name;
	/// otherwise the language by the characters of the text.
	///
	/// Заголовок колонки: русский текст (по символам) — «Русский»; один язык в папке — его название;
	/// иначе — язык по символам текста.
	fn lang_title(&self, d: &compare::Data, right: bool) -> &'static str {
		let by_text = side_lang(d, right);
		if by_text.is_empty() || by_text == tr("Русский", "Russian") {
			return by_text;
		}
		match self.col_langs[right as usize].as_slice() {
			[one] => compare::langs().iter().find(|t| t.0 == *one).map(|t| t.2).unwrap_or(by_text),
			_ => by_text,
		}
	}

	fn load_dict(&mut self, path: &std::path::Path, force: bool) {
		let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
		if !force && self.dict_path == path && self.dict_mtime == mtime && !self.dict.is_empty() {
			return;
		}
		match read_dict(path) {
			Ok(words) => {
				self.dict = words;
				self.dict_path = path.to_path_buf();
				self.dict_mtime = mtime;
				self.dict_err = None;
			}
			Err(e) => {
				self.dict.clear();
				self.dict_path = path.to_path_buf();
				self.dict_err = Some(e.clone());
				if force {
					self.dialog = Dialog::Info(trf!("Не удалось прочитать словарь:\n{e}", "Could not read the dictionary:\n{e}"));
				}
			}
		}
	}

	fn refresh_dict(&mut self) {
		if !self.dict_path.as_os_str().is_empty() {
			let p = self.dict_path.clone();
			self.load_dict(&p, false);
		}
	}

	fn do_search(&mut self) {
		self.refresh_dict();
		compare::EXACT.store(self.whole, Ordering::Relaxed);
		compare::CASE.store(self.case, Ordering::Relaxed);
		let q = self.search.trim().to_string();
		self.query = q.clone();
		let in_file = self.file_sel;
		if in_file > 0 && q.is_empty() && self.loading.is_none() {
			self.show_file();
			return;
		}
		self.inline = None;
		if self.loading.is_some() {
			self.search_pending = true;
			self.rows.clear();
			self.searched = false;
			self.found = None;
			self.chip = None;
			self.reset_layouts();
			return;
		}
		if self.data.is_none() {
			if self.loading.is_none() {
				self.dialog = Dialog::Info(tr("Сначала нажмите «Загрузить».", "Click “Load” first.").into());
			}
			return;
		}
		let who = if self.chars.open { self.chars.sel } else { None };
		if who.is_some() && q.is_empty() {
			self.chars_select(who);
			return;
		}
		let d = self.data.as_ref().unwrap();
		let (mut all, mut total) = compare::search(d, &q, 0, self.whole, usize::MAX);
		if in_file > 0
			&& let Some(&(fa, fb)) = d.files.values().nth(in_file - 1)
		{
			all.retain(|&i| (fa..fb).contains(&i));
			total = all.len();
		}
		let who_name = who.and_then(|id| self.chars.list.iter().find(|r| r.id == id)).map(|r| format!("{}: ", r.name)).unwrap_or_default();
		if let Some(id) = who {
			let ids = self.char_ids(id);
			all.retain(|&i| Self::row_who(&d.pairs[i]).is_some_and(|w| ids.contains(&w)));
			total = all.len();
		}

		let rows: Vec<usize> = all[..all.len().min(LIMIT)].to_vec();
		let files: std::collections::BTreeSet<&str> = rows.iter().map(|&i| d.pairs[i].file.as_str()).collect();
		let (nf, shown, who_name) = (files.len(), rows.len(), who_name.clone());
		self.found = Some(lang_text(move || who_name.clone() + &if total == 0 {
			tr("Ничего не найдено", "Nothing found").to_string()
		} else if total > shown {
			trf!("Найдено: {} в {} — показаны первые {}", "Found: {} in {} — the first {} are shown", plural(total, tr("строка", "line"), tr("строки", "lines"), tr("строк", "lines")), plural(nf, tr("файле", "file"), tr("файлах", "files"), tr("файлах", "files")), group(shown))
		} else {
			trf!("Найдено: {} в {}", "Found: {} in {}", plural(total, tr("строка", "line"), tr("строки", "lines"), tr("строк", "lines")), plural(nf, tr("файле", "file"), tr("файлах", "files"), tr("файлах", "files")))
		}));
		self.chip = None;
		let words = compare::ru_words_for_query(&self.dict, &q);
		if !words.is_empty() && total > 0 {
			let each: Vec<(String, usize, usize)> = words.iter().map(|w| { let (t, l) = compare::count_ru(d, &all, w); (w.to_string(), t, l) }).collect();
			let (t_any, l_any) = if words.len() <= 2 { (0, 0) } else { compare::count_ru_any(d, &all, &words) };
			self.chip = Some(lang_text(move || if each.len() <= 2 {
				each
					.iter()
					.map(|(w, t, l)| trf!("«{w}» в русском: {} (в {})", "“{w}” in Russian: {} (in {})", plural(*t, tr("раз", "time"), tr("раза", "times"), tr("раз", "time")), plural(*l, tr("строке", "line"), tr("строках", "lines"), tr("строках", "lines"))))
					.collect::<Vec<_>>()
					.join(" · ")
			} else {
				let list: Vec<String> = each.iter().map(|(w, t, _)| format!("{w} {t}")).collect();
				trf!("в русском: {} (в {}) — {}", "in Russian: {} (in {}) — {}", plural(t_any, tr("раз", "time"), tr("раза", "times"), tr("раз", "time")), plural(l_any, tr("строке", "line"), tr("строках", "lines"), tr("строках", "lines")), list.join(", "))
			}));
		}
		self.rows = rows;
		self.total = total;
		self.searched = true;
		self.selected = None;
		self.scroll_top = true;
		self.reset_layouts();
	}

	fn show_file(&mut self) {
		if self.file_sel == 0 {
			return;
		}
		self.refresh_dict();
		self.query = self.search.trim().to_string();
		let Some(d) = self.data.as_ref() else { return };
		if let Some(&(a, b)) = d.files.values().nth(self.file_sel - 1) {
			self.rows = (a..b).collect();
			self.total = b - a;
			let n = b - a;
			self.found = Some(lang_text(move || trf!("{} в файле", "{} in the file", plural(n, tr("строка", "line"), tr("строки", "lines"), tr("строк", "lines")))));
			self.chip = None;
			self.searched = true;
			self.selected = None;
			self.inline = None;
			self.scroll_top = true;
			self.reset_layouts();
		}
	}

	fn reset_layouts(&mut self) {
		if self.top_row > 0 && self.top_row < self.rows.len() && self.anchor.is_none() {
			self.anchor = Some((self.top_row, self.top_off));
		}
		self.layouts = (0..self.rows.len()).map(|_| None).collect();
		self.layout_next = 0;
		let (ten, tru) = compare::pair_terms_for_query(&self.dict, &self.query);
		let hits: Vec<String> = self.query.split_whitespace().map(compare::search_key).filter(|w| !w.is_empty()).collect();
		self.terms = (ten, tru, hits);
	}

	fn row_text(&self, i: usize, col: usize) -> Option<String> {
		let d = self.data.as_ref()?;
		let p = &d.pairs[*self.rows.get(i)?];
		let side = if col == 1 { &p.en } else { &p.ru };
		side.as_ref().map(|s| compare::clean(&s.text, true))
	}

	/// Only the file name, without the folder: "c0000.json".
	///
	/// Только имя файла, без папки: «c0000.json».
	fn row_file(&self, i: usize) -> Option<String> {
		let d = self.data.as_ref()?;
		let p = &d.pairs[*self.rows.get(i)?];
		Some(display_name(p))
	}

	fn layout_row(&self, ui: &egui::Ui, i: usize, wen: f32, wru: f32) -> RowLayout {
		let p = &self.pal;
		let d = self.data.as_ref().unwrap();
		let pair = &d.pairs[self.rows[i]];
		let icons_on = self.btn.on;
		let rank: Option<Vec<u32>> = None;
		let rec = self.ui_extra.get(&self.rows[i]).copied().filter(|_| icons_on);

		let make = |side: &Option<compare::Side>, dict_terms: &[String], w: f32| -> (Arc<egui::Galley>, Vec<(usize, usize, u32)>) {
			let mut icons: Vec<(usize, usize, u32)> = Vec::new();
			let mut job = egui::text::LayoutJob::default();
			job.wrap.max_width = w.max(20.0);
			let z = self.zoom;
			let fmt = |bg: Color32, color: Color32| egui::TextFormat { font_id: f_body(14.0 * z), color, background: bg, line_height: Some(20.3 * z), ..Default::default() };
			let label = self.side_label(pair, side, std::ptr::eq(side, &pair.ru));
			if let Some((t, tag)) = &label {
				job.append(&format!("{t}\n"), 0.0, egui::TextFormat { font_id: f_semi(12.5 * z), color: if *tag { p.muted } else { p.ok_strong }, line_height: Some(19.0 * z), ..Default::default() });
			}
			let pre = label.as_ref().map_or(0, |(t, _)| t.chars().count() + 1);
			match side {
				None => job.append(tr("— пусто —", "— empty —"), 0.0, fmt(Color32::TRANSPARENT, p.muted)),
				Some(s) if pair.service && compare::identifier(&s.text) => {
					job.append(tr("—НЕ ТРОГАТЬ— ", "-DO NOT TOUCH- "), 0.0, egui::TextFormat { font_id: f_semi(13.0 * z), color: p.warn, line_height: Some(20.3 * z), ..Default::default() });
					job.append(s.text.trim(), 0.0, fmt(Color32::TRANSPARENT, p.muted));
				}
				Some(s) if self.show_codes => codes_into(&mut job, &s.text, &self.terms.2, dict_terms, z, p),
				Some(s) => {
					let ru_side = std::ptr::eq(side, &pair.ru);
					let named = {
						let mut out = String::with_capacity(s.text.len());
						let mut rest = s.text.as_str();
						while let Some(pp) = rest.find('{') {
							out.push_str(&rest[..pp]);
							let r = &rest[pp..];
							let mut done = false;
							for (code, kind, lab) in [("{17}{", 0u8, tr("предмет", "item")), ("{21}{", 1u8, tr("ремесло", "craft"))] {
								if let Some(a) = r.strip_prefix(code)
									&& let Some(e) = a.find('}')
									&& let Ok(id) = a[..e].parse::<u32>() {
										let nm = self.code_names.get(&(kind, id)).and_then(|&k| {
											let pr = &d.pairs[k];
											(if ru_side { pr.ru.as_ref().or(pr.en.as_ref()) } else { pr.en.as_ref() }).map(|x| compare::clean(&x.text, false))
										}).filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{lab} {id}"));
										out.push('\u{FDD0}');
										out.push_str(&nm);
										out.push('\u{FDD1}');
										rest = &a[e + 1..];
										done = true;
										break;
									}
							}
							if !done {
								out.push('{');
								rest = &r[1..];
							}
						}
						out.push_str(rest);
						out
					};
					let with_icons = crate::liberl_buttons::has_codes(&named);
					let mut text = if with_icons { compare::clean(&crate::liberl_buttons::mark_codes(&named), true) } else { compare::clean(&named, true) };
					if let Some(c) = rec.and_then(|c| char::from_u32(crate::liberl_buttons::SENT0 + c)) {
						text = format!("{c} {text}");
					}
					if let Some(tail) = &rank {
						let t: String = tail.iter().filter_map(|&c| char::from_u32(crate::liberl_buttons::SENT0 + c)).collect();
						if !t.is_empty() {
							text = format!("{text} {t}");
						}
					}
					let mut dim: Vec<bool> = Vec::new();
					{
						let (mut on, mut plain) = (false, String::with_capacity(text.len()));
						for c in text.chars() {
							match c {
								'\u{FDD0}' => on = true,
								'\u{FDD1}' => on = false,
								_ => {
									plain.push(c);
									dim.push(on);
								}
							}
						}
						text = plain;
					}
					let chars: Vec<char> = text.chars().collect();
					let mut mark = vec![0u8; chars.len()];
					let mut out_n = pre;
					for (a, b) in compare::highlights(&text, &self.terms.2) {
						for m in &mut mark[a..b.min(chars.len())] {
							*m = 1;
						}
					}
					for (a, b) in compare::highlights(&text, dict_terms) {
						for m in &mut mark[a..b.min(chars.len())] {
							*m = 2;
						}
					}
					let mut k = 0;
					while k < chars.len() {
						let m = mark[k];
						let mut e = k;
						while e < chars.len() && mark[e] == m && dim[e] == dim[k] {
							e += 1;
						}
						let bg = match m {
							1 => p.hit,
							2 => p.dict,
							_ => Color32::TRANSPARENT,
						};
						let mut a = k;
						while a < e {
							let mut b = a;
							while b < e && crate::liberl_buttons::code_of(chars[b]).is_none() {
								b += 1;
							}
							if b > a {
								let seg: String = chars[a..b].iter().collect();
								out_n += b - a;
								job.append(&seg, 0.0, fmt(bg, if dim[k] { p.accent } else { p.text }));
							}
							if b < e {
								let n = crate::liberl_buttons::code_of(chars[b]).unwrap_or(0);
								if icons_on && self.btn.drawable(n) {
									let asp = self.btn.aspect(n).clamp(0.6, 3.5);
									job.append("\u{2003}", 2.0, egui::TextFormat { font_id: f_body(21.0 * asp * z), color: Color32::TRANSPARENT, background: bg, line_height: Some(20.3 * z), ..Default::default() });
									icons.push((out_n, 1, n));
									out_n += 1;
								} else {
									let lab = format!(" {n} ");
									out_n += lab.chars().count();
									job.append(&lab, 1.0, egui::TextFormat { font_id: f_mono(11.5 * z), color: p.muted, background: p.div2, line_height: Some(20.3 * z), ..Default::default() });
								}
								b += 1;
							}
							a = b;
						}
						k = e;
					}
					if chars.is_empty() {
						job.append(" ", 0.0, fmt(Color32::TRANSPARENT, p.text));
					}
				}
			}
			(ui.fonts(|f| f.layout_job(job)), icons)
		};
		let (en, en_icons) = make(&pair.en, &self.terms.0, wen);
		let (ru, ru_icons) = make(&pair.ru, &self.terms.1, wru);
		let ok = if self.mark_ok {
			compare::dict_status(&pair.en.as_ref().map(|s| s.text.clone()).unwrap_or_default(), &pair.ru.as_ref().map(|s| s.text.clone()).unwrap_or_default(), &self.dict)
		} else {
			0
		};
		let mut h = en.size().y.max(ru.size().y).max(34.0) + 18.0;
		if self.row_face(i).is_some() {
			h = h.max(FACE + 10.0);
		}
		if self.row_voice(i).is_some() {
			h = h.max(64.0);
		}
		RowLayout { h, en, ru, ok, ru_icons, en_icons }
	}

	/// Portrait set of the current game: the game's folder with the atlas.
	///
	/// Набор портретов текущей игры — папка игры с атласом.
	fn face_pack() -> &'static str {
		use liberl_tool::liberl::game::{self, Game};
		match game::current() {
			Game::Sky1 => "Sky-1",
			Game::Sky2 => "Sky-2",
		}
	}

	/// Atlas cell of a row's portrait, by the speaker ID (scene lines and t_active_voice rows).
	///
	/// Клетка атласа портрета строки — по ID говорящего (реплики сцен и строки t_active_voice).
	fn row_face(&self, i: usize) -> Option<u32> {
		if !self.show_faces {
			return None;
		}
		let d = self.data.as_ref()?;
		let pair = &d.pairs[*self.rows.get(i)?];
		let t = cal_tables(Self::face_pack());
		if let Some(cell) = row_skin(t, pair).and_then(|m| t.models.get(m)).and_then(|x| x.0) {
			return Some(cell);
		}
		t.cells.get(&Self::row_who(pair)?).copied()
	}

	fn side_label(&self, pair: &compare::Pair, side: &Option<compare::Side>, ru: bool) -> Option<(String, bool)> {
		let s = side.as_ref()?;
		if !s.tag.is_empty() {
			return Some((s.tag.clone(), true));
		}
		if !s.name.is_empty() {
			return Some((s.name.clone(), false));
		}
		let id = Self::row_who(pair)?;
		if let Some(n) = self.data.as_ref().and_then(|d| d.names[ru as usize].get(&id)) {
			return Some((n.clone(), false));
		}
		let listed = || {
			let r = self.chars.list.iter().find(|r| r.id == id || r.ids.contains(&id))?;
			let n = r.name.trim_end_matches(tr(" (сцена)", " (scene)")).trim().to_string();
			(!n.is_empty() && !n.starts_with('(') && n != tr("Система", "System")).then_some(n)
		};
		if ru {
			let en = pair.en.as_ref().map(|x| x.name.clone()).filter(|n| !n.is_empty())
				.or_else(|| self.data.as_ref().and_then(|d| d.names[0].get(&id).cloned()))
				.or_else(listed)?;
			let ru = self.name_pairs_for(id).into_iter().find(|(e, r, _)| *e == en && !r.is_empty())?.1;
			return Some((ru, false));
		}
		listed().map(|n| (n, false))
	}

	fn row_pairs(&self, id: u32) -> Vec<(String, String, usize)> {
		let mut m: HashMap<(String, String), usize> = HashMap::new();
		for i in self.char_ids(id) {
			for (e, r, c) in self.name_pairs_for(i) {
				*m.entry((e, r)).or_default() += c;
			}
		}
		let mut v: Vec<(String, String, usize)> = m.into_iter().map(|((e, r), c)| (e, r, c)).collect();
		v.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| (&a.0, &a.1).cmp(&(&b.0, &b.1))));
		v
	}

	fn name_pairs_for(&self, id: u32) -> Vec<(String, String, usize)> {
		let Some(d) = self.data.as_ref() else { return Vec::new() };
		let mut cache = self.name_pairs.borrow_mut();
		let key = d.pairs.as_ptr() as usize ^ d.pairs.len();
		if cache.0 != key {
			let mut m: HashMap<u32, HashMap<(String, String), usize>> = HashMap::new();
			for p in &d.pairs {
				let (e, r) = line_names(p);
				if let (Some(w), false) = (Self::row_who(p), e.is_empty() && r.is_empty()) {
					*m.entry(w).or_default().entry((e, r)).or_default() += 1;
				}
			}
			let all = m
				.into_iter()
				.map(|(w, c)| {
					let mut v: Vec<(String, String, usize)> = c.into_iter().map(|((e, r), n)| (e, r, n)).collect();
					v.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| (&a.0, &a.1).cmp(&(&b.0, &b.1))));
					(w, v)
				})
				.collect();
			*cache = (key, all);
		}
		cache.1.get(&id).cloned().unwrap_or_default()
	}

	fn row_who(pair: &compare::Pair) -> Option<u32> {

		if let Some(id) = pair.who {
			let t = cal_tables(Self::face_pack());
			if id == 65534 && !pair.func.is_empty() {
				let f = pair.func.to_lowercase();
				let stem = pair.file.rsplit('/').next().unwrap_or("").trim_end_matches(".json").to_lowercase();
				let map = stem.split('_').next().unwrap_or("");
				if let Some(&npc) = t.talk.get(&format!("{stem}|{f}")).or_else(|| t.talk.get(&format!("{map}|{f}"))).or_else(|| t.talk.get(&format!("|{f}"))) {
					return Some(npc);
				}
			}
			if !t.names.contains_key(&id)
				&& let Some(&real) = row_skin(t, pair).and_then(|m| t.model_id.get(m)) {
					return Some(real);
				}
			return Some(id);
		}
		if !pair.file.ends_with("t_active_voice.xlsx") {
			return None;
		}
		let rest = pair.id.strip_prefix("ActiveVoiceTableData#")?;
		let n: u32 = rest.strip_suffix(".voice_subtitle").or_else(|| rest.strip_suffix(".dialogue"))?.parse().ok()?;
		cal_tables(Self::face_pack()).voice.get(&n).copied()
	}

	/// Whether the line is voiced (t_active_voice rows).
	///
	/// Озвучена ли реплика — строки t_active_voice.
	fn row_voice(&self, i: usize) -> Option<String> {
		let d = self.data.as_ref()?;
		let pair = &d.pairs[*self.rows.get(i)?];
		(pair.file.ends_with("t_active_voice.xlsx") && (pair.id.ends_with(".voice_subtitle") || pair.id.ends_with(".dialogue"))).then(|| tr("голос", "voice").to_string())
	}

	/// Portrait by face code (loaded on first display). None if the package has no such face.
	///
	/// Портрет по коду лица (загружается при первом показе). None — такого лица в пакете нет.
	fn face(&mut self, ctx: &egui::Context, code: u32) -> Option<egui::TextureHandle> {
		let game = Self::face_pack();
		if let Some(t) = self.face_tex.get(&(game, code)) {
			return t.clone();
		}
		let atlas = self.atlas.entry(game).or_insert_with(|| crate::liberl_buttons::pack::get(&format!("{game}/portraits.png")).and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgba8()));
		let img = atlas.as_ref().and_then(|a| {
			let (x, y) = ((code % CELL_COLS) * CELL, (code / CELL_COLS) * CELL);
			(x + CELL <= a.width() && y + CELL <= a.height()).then(|| image::imageops::crop_imm(a, x, y, CELL, CELL).to_image())
		});
		let tex = img.map(|img| {
			let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
			ctx.load_texture(format!("face{game}_{code}"), ci, egui::TextureOptions::LINEAR)
		});
		self.face_tex.insert((game, code), tex.clone());
		tex
	}

	fn open_inline(&mut self, row: usize, col: usize) {
		let text = if col == 0 { self.row_file(row) } else { self.row_text(row, col) };
		if let Some(t) = text {
			self.inline = Some(Inline { row, col, text: t });
			self.selected = Some(row);
		}
	}

	/// Dropping folders on the window: one goes into the field under the cursor (left half: original, right half:
	/// translation); two go left and right. Ignored while loading.
	///
	/// Перетаскивание папок в окно: одна — в поле под курсором (левая половина — английские, правая — русские),
	/// две — первая английская, вторая русская. Во время загрузки не принимается.
	fn drag_and_drop(&mut self, ctx: &egui::Context) {
		let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
		let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).filter(|p| p.is_dir()).collect());
		let pos = ctx.input(|i| i.pointer.hover_pos());
		if hovering && self.loading.is_none() {
			let p = self.pal;
			let screen = ctx.screen_rect().shrink(8.0);
			let right = pos.map(|pp| pp.x >= self.drop_split).unwrap_or(false);
			egui::Area::new(egui::Id::new("drop")).order(egui::Order::Foreground).fixed_pos(Pos2::ZERO).show(ctx, |ui| {
				ui.painter().rect_filled(screen, 12, p.bg.gamma_multiply(0.86));
				let half = |r: bool| if r { Rect::from_min_max(Pos2::new(self.drop_split.min(screen.max.x), screen.min.y), screen.max) } else { Rect::from_min_max(screen.min, Pos2::new(self.drop_split.min(screen.max.x), screen.max.y)) };
				for r in [false, true] {
					let rr = half(r).shrink(6.0);
					let on = r == right;
					let st = Stroke::new(if on { 2.5 } else { 1.0_f32 }, if on { p.accent } else { p.div });
					ui.painter().extend(egui::Shape::dashed_line(&[rr.left_top(), rr.right_top(), rr.right_bottom(), rr.left_bottom(), rr.left_top()], st, 8.0, 6.0));
					ui.painter().text(rr.center(), Align2::CENTER_CENTER, tr("Яп/Англ/Рус файлы", "JP/EN/RU files"), f_semi(22.0), if on { p.accent } else { p.muted });
				}
			});
		}
		if dropped.is_empty() || self.loading.is_some() {
			return;
		}
		if dropped.len() >= 2 {
			self.en = dropped[0].display().to_string();
			self.ru = dropped[1].display().to_string();
			self.reset_lang(false);
			self.reset_lang(true);
			self.flash(tr("Указаны обе папки — нажмите «Загрузить»", "Both folders are set — click “Load”"));
		} else if pos.map(|pp| pp.x >= self.drop_split).unwrap_or(!self.en.trim().is_empty()) {
			self.ru = dropped[0].display().to_string();
			self.reset_lang(true);
			self.flash(tr("Правая папка указана", "The right folder is set"));
		} else {
			self.en = dropped[0].display().to_string();
			self.reset_lang(false);
			self.flash(tr("Левая папка указана", "The left folder is set"));
		}
		self.save_settings();
	}

	/// Opens the row's file (original or translation) at its line: in Notepad++ or VS Code if installed, otherwise
	/// in the default program. The file is only opened, never changed.
	///
	/// Открыть файл строки (английский или русский) на её номере строки: Notepad++ или VS Code, если есть; иначе
	/// программой по умолчанию. Сверка файл только открывает.
	fn open_file(&mut self, row: usize, ru: bool) {
		if let Some(&i) = self.rows.get(row) {
			self.open_pair_file(i, ru);
		}
	}

	/// The same by pair index (the finding menu on the Checks tab).
	///
	/// То же по номеру пары (меню находки в «Проверках»).
	fn open_pair_file(&mut self, i: usize, ru: bool) {
		let Some(d) = self.data.as_ref() else { return };
		let Some(pair) = d.pairs.get(i) else { return };
		let side = if ru { &pair.ru } else { &pair.en };
		let msg = match side {
			None => tr("Этой строки в файле нет", "This line is not in the file").to_string(),
			Some(s) => match open_at_line(&s.path, s.line) {
				Ok(how) => trf!("Открыто: {} — {how}", "Opened: {} — {how}", s.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
				Err(e) => e,
			},
		};
		self.flash(&msg);
	}

	fn show_name(&mut self, row: usize, ru: bool) {
		enum Go { Pair(usize), At(PathBuf, usize, String), Say(String) }
		let go = (|| {
			let d = self.data.as_ref()?;
			let pair = d.pairs.get(*self.rows.get(row)?)?;
			let Some(s) = (if ru { pair.ru.as_ref() } else { pair.en.as_ref() }) else { return Some(Go::Say(tr("Этой строки в файле нет", "This line is not in the file").into())) };
			if !s.name.is_empty() {
				let line = name_line(&s.path, &s.name).unwrap_or(s.line);
				return Some(Go::At(s.path.clone(), line, s.name.clone()));
			}
			let Some(id) = Self::row_who(pair) else { return Some(Go::Say(tr("У этой строки нет говорящего", "This line has no speaker").into())) };
			Some(match d.name_rows[ru as usize].get(&id) {
				Some(&j) => Go::Pair(j),
				None => Go::Say(trf!("Персонажа {id} нет в t_name {} папки", "Character {id} is not in t_name of the {} folder", if ru { tr("правой", "right") } else { tr("левой", "left") })),
			})
		})();
		match go {
			Some(Go::Pair(j)) => self.open_pair_file(j, ru),
			Some(Go::At(path, line, name)) => {
				let msg = match open_at_line(&path, line) {
					Ok(how) => trf!("Имя «{name}» задано в сцене {} — {how}", "The name “{name}” is set in scene {} — {how}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
					Err(e) => e,
				};
				self.flash(&msg);
			}
			Some(Go::Say(m)) => self.flash(&m),
			None => {}
		}
	}

	fn copy(&mut self, ctx: &egui::Context, row: usize, what: u8) {
		let Some(d) = self.data.as_ref() else { return };
		let Some(&i) = self.rows.get(row) else { return };
		let p = &d.pairs[i];
		let side = |s: &Option<compare::Side>| s.as_ref().map(|s| compare::clean(&s.text, true)).unwrap_or_default();
		let (t, label) = match what {
			1 => (side(&p.en), tr("левый столбец", "left column")),
			2 => (side(&p.ru), tr("правый столбец", "right column")),
			3 => (display_name(p), tr("имя файла", "file name")),
			_ => (format!("{}\n{}", side(&p.en), side(&p.ru)), tr("оба", "both")),
		};
		ctx.copy_text(t);
		self.flash(&trf!("Скопировано: {label}", "Copied: {label}"));
	}

	fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, x0: f32, w: f32, y: f32) {
		let p = self.pal;
		let gap = 14.0;
		let last = 170.0;
		let unit = (w - last - gap * 3.0) / 2.8;
		let (c1, c2, c3) = (unit, unit, unit * 0.8);
		let lh = 16.0;
		let busy = self.loading.is_some();
		let caption = |ui: &egui::Ui, x: f32, w: f32, side: &str| {
			let long = ui.fonts(|f| f.layout_job(caps_job(&trf!("{side}: оригинал или перевод (EN/JP/RU)", "{side}: original or translation (EN/JP/RU)"), p.muted)));
			let g = if long.size().x <= w - 8.0 { long } else { ui.fonts(|f| f.layout_job(caps_job(&trf!("{side} колонка", "{side} column"), p.muted))) };
			ui.painter().galley(Pos2::new(x, y), g, p.muted);
		};
		caption(ui, x0, c1, tr("Левая", "Left"));
		let fy = y + lh + 5.0;
		{
			let (ch, cl) = path_and_browse(ui, &p, "en", &mut self.en, Rect::from_min_size(Pos2::new(x0, fy), Vec2::new(c1, 36.0)), !busy);
			if cl
				&& let Some(d) = pick_folder(&self.en) {
					self.en = d.display().to_string();
					self.reset_lang(false);
					self.save_settings();
				}
			if ch {
				self.reset_lang(false);
				self.save_settings();
			}
		}
		let x2 = x0 + c1 + gap;
		self.drop_split = x2 - gap / 2.0;
		caption(ui, x2, c2, tr("Правая", "Right"));
		{
			let rect = Rect::from_min_size(Pos2::new(x2, fy), Vec2::new(c2, 36.0));
			let (ch, cl) = path_and_browse(ui, &p, "ru", &mut self.ru, rect, !busy);
			if cl
				&& let Some(d) = pick_folder(&self.ru) {
					self.ru = d.display().to_string();
					self.reset_lang(true);
					self.save_settings();
				}
			if ch {
				self.reset_lang(true);
				self.save_settings();
			}
		}
		let x3 = x2 + c2 + gap;
		ui.painter().galley(Pos2::new(x3, y), ui.fonts(|f| f.layout_job(caps_job(tr("Словарь", "Dictionary"), p.muted))), p.muted);
		{
			let full_r = Rect::from_min_size(Pos2::new(x3, fy), Vec2::new(c3, 36.0));
			let font = f_body(13.0);
			let bw = small_button_width(ui, tr("Выбрать", "Choose"), true);
			let rect = Rect::from_min_max(full_r.min, Pos2::new(full_r.max.x - bw - 8.0, full_r.max.y));
			ui.painter().rect(rect, 8, p.surface, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
			let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(Pos2::new(rect.max.x + 8.0, rect.min.y), full_r.max)));
			let resp = small_button(&mut bu, &p, tr("Выбрать", "Choose"), Some("book"), 36.0, true, p.text);
			let trect = Rect::from_min_max(Pos2::new(rect.min.x + 11.0, rect.min.y), Pos2::new(rect.max.x - 8.0, rect.max.y));
			let mut job = egui::text::LayoutJob::default();
			if self.dict_path.as_os_str().is_empty() {
				job.append(tr("не выбран", "not chosen"), 0.0, egui::TextFormat { font_id: font.clone(), color: p.muted, ..Default::default() });
			} else if !self.dict_path.is_file() {
				job.append(tr("файл не найден", "file not found"), 0.0, egui::TextFormat { font_id: font.clone(), color: p.warn, ..Default::default() });
			} else if self.dict_err.is_some() {
				job.append(tr("ошибка в словаре", "error in the dictionary"), 0.0, egui::TextFormat { font_id: font.clone(), color: p.warn, ..Default::default() });
			} else {
				let name = self.dict_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
				job.append(&name, 0.0, egui::TextFormat { font_id: font.clone(), color: p.text, ..Default::default() });
				job.append(&format!("  {}", plural(self.dict.len(), tr("слово", "word"), tr("слова", "words"), tr("слов", "words"))), 0.0, egui::TextFormat { font_id: font.clone(), color: p.muted, ..Default::default() });
			}
			job.wrap = egui::text::TextWrapping { max_width: trect.width(), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
			let g = ui.fonts(|f| f.layout_job(job));
			ui.painter().with_clip_rect(trect).galley(Pos2::new(trect.min.x, trect.center().y - g.size().y / 2.0), g, p.text);
			let resp = resp.on_hover_text(if let Some(e) = &self.dict_err { e.clone() } else { tr("Словарь: .dat, .json или .txt — подсветка и отметка строк «как в словаре»", "Dictionary: .dat, .json or .txt — highlighting and marking lines “as in the dictionary”").into() });
			if resp.clicked() {
				let start = self.dict_path.parent().map(|d| d.display().to_string()).unwrap_or_default();
				if let Some(f) = pick_files(&start, tr("Выберите словарь", "Choose a dictionary"), tr("Словарь", "Dictionary"), &["dat", "json", "txt"], false).into_iter().next() {
					self.load_dict(&f, true);
					self.save_settings();
					self.reset_layouts();
				}
			}
		}
		let x4 = x3 + c3 + gap;
		let prog = self.loading.as_ref().map(|l| {
			let t = l.total.load(Ordering::SeqCst);
			if t == 0 { 0.0 } else { l.done.load(Ordering::SeqCst) as f32 / t as f32 }
		});
		let status = match prog {
			Some(pr) => trf!("Загрузка… {}%", "Loading… {}%", (pr * 100.0).round() as i32),
			None => self.load_status.clone(),
		};
		let mut job = egui::text::LayoutJob::default();
		if self.load_warn > 0 && prog.is_none() {
			job.append(&trf!("Не прочитано: {}", "Not read: {}", plural(self.load_warn, tr("файл", "file"), tr("файла", "files"), tr("файлов", "files"))), 0.0, egui::TextFormat { font_id: f_body(11.0), color: p.warn, ..Default::default() });
		} else {
			job.append(&status, 0.0, egui::TextFormat { font_id: f_body(11.0), color: p.muted, ..Default::default() });
		}
		job.wrap = egui::text::TextWrapping { max_width: last, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
		let g = ui.fonts(|f| f.layout_job(job));
		let sresp = ui.interact(Rect::from_min_size(Pos2::new(x4, y), Vec2::new(last, lh)), ui.id().with("loadstat"), Sense::hover());
		ui.painter().galley(Pos2::new(x4 + (last - g.size().x) / 2.0, y + 2.0), g, p.muted);
		if self.load_warn > 0
			&& let Some(d) = &self.data {
				sresp.on_hover_text(trf!("{}\n\nНе прочитаны (ошибка в файле — например, «\\» без n):\n{}", "{}\n\nNot read (an error in the file — e.g. “\\” without n):\n{}", self.load_status, d.warnings.iter().take(10).cloned().collect::<Vec<_>>().join("\n")));
			}
		{
			let rect = Rect::from_min_size(Pos2::new(x4, fy), Vec2::new(last, 36.0));
			let mut r = ui.new_child(egui::UiBuilder::new().max_rect(rect));
			if primary_button_icon(&mut r, &p, if busy { tr("Загрузка…", "Loading…") } else { tr("Загрузить", "Load") }, Some("download"), Vec2::new(last, 36.0), 8, f_semi(17.0), !busy).clicked() {
				self.start_load(ctx);
			}
			let pr = prog.unwrap_or(if self.data.is_some() { 1.0 } else { 0.0 });
			if pr > 0.0 {
				let bar = Rect::from_min_size(Pos2::new(rect.min.x, rect.max.y - 3.0), Vec2::new(rect.width() * pr.clamp(0.0, 1.0), 3.0));
				ui.painter().with_clip_rect(bar).rect_filled(rect, 8, p.ok_strong);
			}
		}
	}

	/// Top bar: program icon and name, version, games; on the right the theme, hints and About.
	///
	/// Верхняя полоса: значок и имя программы, версия, игры; справа «Тема», «Подсказки», «О программе».
	fn top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, full: Rect) -> f32 {
		let p = self.pal;
		let h = 52.0;
		let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), h));
		ui.painter().rect_filled(bar, 0, p.surface);
		ui.painter().line_segment([Pos2::new(bar.min.x, bar.max.y - 0.5), Pos2::new(bar.max.x, bar.max.y - 0.5)], Stroke::new(1.0_f32, p.div));
		let (name, ver, games) = ("LiberlCompare", env!("VER_LIBERLCOMPARE"), "Sky 1st · Sky 2nd");
		let ver = format!("{ver}{}", env!("VER_SUFFIX"));
		let cy = bar.center().y;
		let mut x = bar.min.x + 22.0;
		let logo = Rect::from_min_size(Pos2::new(x, cy - 15.0), Vec2::splat(30.0));
		ui.painter().rect_filled(logo, 7, p.accent);
		paint_icon(ui, "columns", logo.shrink(6.0), p.on_accent);
		x = logo.max.x + 12.0;
		let g = ui.painter().layout_no_wrap(name.to_string(), f_semi(15.0), p.text);
		let gw = g.size().x;
		ui.painter().galley(Pos2::new(x, cy - g.size().y / 2.0), g, p.text);
		x += gw + 10.0;
		let g = ui.painter().layout_no_wrap(ver.trim().to_string(), f_body(11.0), p.muted);
		let vr = Rect::from_min_size(Pos2::new(x, cy - 10.0), Vec2::new(g.size().x + 14.0, 20.0));
		ui.painter().rect_filled(vr, 5, p.div2);
		ui.painter().galley(Pos2::new(vr.min.x + 7.0, cy - g.size().y / 2.0), g, p.muted);
		x = vr.max.x + 12.0;
		let right = Rect::from_min_max(Pos2::new(x, bar.min.y), Pos2::new(bar.max.x - 22.0, bar.max.y));
		let mut r = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)));
		r.spacing_mut().item_spacing.x = 8.0;
		if theme_button(&mut r, &p, 30.0).clicked() {
			self.pal = Pal::get(!self.pal.dark);
			apply_visuals(ctx, &self.pal);
			self.save_settings();
			self.reset_layouts();
		}
		if lang_button(&mut r, &p, 30.0) {
			self.save_settings();
			self.reset_layouts();
		}
		if small_button(&mut r, &p, tr("О программе", "About"), Some("info"), 30.0, true, p.text).clicked() {
			let st = "LiberlCompare.ini";
			self.dialog = Dialog::Info(trf!(
				"{name} {ver}\nДата сборки: {}\nИгры: {}\n\nНастройки: {}\nПапка программы: {}", "{name} {ver}\nBuild date: {}\nGames: {}\n\nSettings: {}\nProgram folder: {}",
				build_date(),
				games.replace(" · ", ", "),
				exe_dir().join(st).display(),
				exe_dir().display()
			));
		}
		if small_button(&mut r, &p, tr("Подсказки", "Tips"), Some("help"), 30.0, true, p.text).clicked() {
			self.dialog = Dialog::Info(
				tr("Ctrl+F — к полю поиска · Enter — найти\nF5 — загрузить заново · Shift+F5 — без кэша\nCtrl+1 / Ctrl+2 — «Сверка» / «Проверки»\nCtrl+колёсико, Ctrl+плюс/минус, Ctrl+0 — масштаб текста таблицы\nF11 — во весь экран\n\nДвойной клик по ячейке — выделить часть текста\nПравый клик — копировать, открыть файл на строке\nCtrl+C — копировать столбец, по которому щёлкнули\nПапки можно перетащить в окно мышью", "Ctrl+F — to the search field · Enter — search\nF5 — reload · Shift+F5 — without cache\nCtrl+1 / Ctrl+2 — “Compare” / “Checks”\nCtrl+wheel, Ctrl+plus/minus, Ctrl+0 — table text size\nF11 — full screen\n\nDouble-click a cell — select part of the text\nRight-click — copy, open the file at the line\nCtrl+C — copy the column you clicked\nFolders can be dragged into the window").into(),
			);
		}
		let space = r.available_width();
		let g = ui.painter().layout_no_wrap(games.to_string(), f_body(12.0), p.muted);
		if g.size().x + 12.0 < space {
			ui.painter().galley(Pos2::new(x, cy - g.size().y / 2.0), g, p.muted);
		}
		h
	}

	fn search_row(&mut self, ui: &mut egui::Ui, x0: f32, w: f32, y: f32) {
		let p = self.pal;
		let h = 42.0;
		let fbtn = 26.0 * 2.0 + ui.fonts(|f| f.layout_no_wrap(tr("Найти", "Find").into(), f_semi(17.0), p.text).size().x);
		let sw = w - fbtn - 12.0;
		let srect = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(sw, h));
		ui.painter().rect(srect, 10, p.surface, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
		paint_icon(ui, "search", Rect::from_min_size(Pos2::new(srect.min.x + 14.0, srect.center().y - 9.0), Vec2::splat(18.0)), p.accent);
		let trect = Rect::from_min_max(Pos2::new(srect.min.x + 14.0 + 18.0 + 10.0, srect.min.y), Pos2::new(srect.max.x - 14.0, srect.max.y));
		let mut c = ui.new_child(egui::UiBuilder::new().max_rect(trect).layout(egui::Layout::left_to_right(egui::Align::Center)));
		let te = egui::TextEdit::singleline(&mut self.search)
			.id(egui::Id::new("search_field"))
			.frame(false)
			.font(f_body(16.0))
			.hint_text(egui::RichText::new(tr("Слово на Яп, Англ, Рус", "Word in JP, EN, RU")).color(p.muted))
			.desired_width(trect.width())
			.margin(egui::Margin::ZERO);
		let resp = c.add(te);
		text_menu(&resp, egui::Id::new("search_field"), &mut self.search, true);
		crate::extra::watch(ui.ctx(), &mut self.search);
		if self.search.trim().is_empty() && !self.terms.2.is_empty() {
			self.terms = Default::default();
			self.query.clear();
			self.reset_layouts();
		}
		let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
		let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(srect.max.x + 12.0, y), Vec2::new(fbtn, h))));
		let find = primary_button_icon(&mut r, &p, tr("Найти", "Find"), Some("search"), Vec2::new(fbtn, h), 10, f_semi(17.0), true).clicked();
		if enter || find {
			self.save_settings();
			self.do_search();
			if enter {
				resp.request_focus();
			}
		}
	}

	fn options_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, x0: f32, w: f32, y: f32) -> f32 {
		let p = self.pal;
		let row = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, 30.0));
		let mut r = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
		r.spacing_mut().item_spacing.x = 18.0;
		let mut whole = self.whole;
		if checkbox(&mut r, &p, &mut whole, tr("Целые слова", "Whole words"), 16.0, f_body(13.0)).changed() {
			self.whole = whole;
			self.save_settings();
			if self.file_sel > 0 {
				self.reset_layouts();
			} else if self.searched && !self.query.is_empty() {
				self.do_search();
			} else {
				self.reset_layouts();
			}
		}
		let mut case = self.case;
		if checkbox(&mut r, &p, &mut case, tr("Учитывать регистр", "Match case"), 16.0, f_body(13.0)).changed() {
			self.case = case;
			self.save_settings();
			if self.searched && !self.query.is_empty() && self.file_sel == 0 {
				self.do_search();
			}
		}
		let mut ok = self.mark_ok;
		if checkbox(&mut r, &p, &mut ok, tr("Отмечать «как в словаре»", "Mark “as in the dictionary”"), 16.0, f_body(13.0)).on_hover_text(tr("Строка зелёная, если в переводе стоят слова из словаря", "The line is green if the translation uses words from the dictionary")).changed() {
			self.mark_ok = ok;
			self.save_settings();
			self.reset_layouts();
		}
		let mut codes = self.show_codes;
		if checkbox(&mut r, &p, &mut codes, tr("коды", "codes"), 16.0, f_body(13.0)).on_hover_text(tr("Показывать коды из скрипта серым. Двойной щелчок и «Копировать столбец» — всегда только текст", "Show script codes in grey. Double-click and “Copy column” always copy the text only")).changed() {
			self.show_codes = codes;
			self.save_settings();
			self.reset_layouts();
		}
		let left_used = r.min_rect().max.x - x0 + 18.0;
		let two = left_used + self.opt_btn_w + 12.0 + 160.0 + 50.0 > w;
		let (row, left_used) = if two { (Rect::from_min_size(Pos2::new(x0, y + 36.0), Vec2::new(w, 30.0)), 0.0) } else { (row, left_used) };
		let mut r = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
		r.spacing_mut().item_spacing.x = 10.0;
		let _ = ctx;
		let bl = if self.btn.on { trf!("Значки: {}", "Icons: {}", crate::liberl_buttons::devices()[self.btn.device]) } else { tr("Значки кнопок: выкл", "Button icons: off").to_string() };
		if small_button(&mut r, &p, &bl, Some("gamepad"), 30.0, true, if self.btn.on { p.accent_strong } else { p.text }).on_hover_text(tr("Значки предметов и кнопок вместо кодов <I…> в тексте", "Item and button icons instead of <I…> codes in the text")).clicked() {
			self.btn_open = true;
		}
		{
			let on = self.chars.open;
			if small_button(&mut r, &p, tr("Персонажи", "Characters"), Some("filter"), 30.0, self.data.is_some(), if on { p.accent_strong } else { p.text }).on_hover_text(tr("Все реплики выбранного персонажа", "All lines of the selected character")).clicked() {
				self.chars.open = !on;
				if on {
					self.chars_select(None);
				}
			}
		}
		self.opt_btn_w = r.min_rect().width();
		r.add_space(12.0);
		let files: Vec<(String, usize)> = self.data.as_ref().map(|d| d.files.iter().map(|(k, (a, b))| (k.clone(), b - a)).collect()).unwrap_or_default();
		let cw = (w * 0.22).clamp(220.0, 380.0).min((r.available_width() - left_used - 60.0).max(160.0));
		if file_picker(&mut r, &p, "file", &files, &mut self.file_sel, cw, 30.0) {
			self.show_file();
		}
		if r.available_width() - left_used >= 40.0 {
			r.label(egui::RichText::new(tr("Файл", "File")).font(f_body(13.0)).color(p.muted));
		}
		if two { 66.0 } else { 30.0 }
	}

	fn result_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, x0: f32, w: f32, y: f32) {
		let p = self.pal;
		let mut x = x0;
		let cy = y + 13.0;
		if self.searched {
			let g = ui.painter().layout_no_wrap(self.found.as_ref().map(|f| f()).unwrap_or_default(), f_semi(19.0), p.text);
			let gw = g.size().x;
			ui.painter().galley(Pos2::new(x, cy - g.size().y / 2.0), g, p.text);
			x += gw + 14.0;
			if let (Some(chip), true) = (self.chip.as_ref().map(|f| f()), self.file_sel == 0) {
				let max = (x0 + w - x) * 0.55;
				let mut job = egui::text::LayoutJob::single_section(chip.clone(), egui::TextFormat { font_id: f_body(12.0), color: p.text, ..Default::default() });
				job.wrap = egui::text::TextWrapping { max_width: max, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
				let g = ui.fonts(|f| f.layout_job(job));
				let cr = Rect::from_min_size(Pos2::new(x, cy - 11.0), Vec2::new(g.size().x + 20.0, 22.0));
				ui.painter().rect_filled(cr, 11, p.dict);
				ui.painter().galley(Pos2::new(cr.min.x + 10.0, cr.center().y - g.size().y / 2.0), g, p.text);
				x = cr.max.x + 14.0;
			}
		}
		let _ = (ctx, x);
	}

	/// Middle-button scrolling as in a browser: a middle click in `body` sets the anchor, then the list moves at a speed
	/// that depends on the distance to the cursor; a click, Esc or another middle click stops it. Returns the speed per frame.
	///
	/// Прокрутка нажатым колёсиком, как в браузере: щелчок колёсиком в `body` — точка отсчёта, дальше список
	/// едет со скоростью по расстоянию до курсора; щелчок, Esc или ещё раз колёсико — стоп. Скорость за кадр.
	fn auto_scroll(&mut self, ctx: &egui::Context, body: Rect) -> f32 {
		let (mid, pos, any_other) = ctx.input(|i| {
			(
				i.pointer.button_pressed(egui::PointerButton::Middle),
				i.pointer.hover_pos(),
				i.pointer.button_pressed(egui::PointerButton::Primary) || i.pointer.button_pressed(egui::PointerButton::Secondary) || i.key_pressed(egui::Key::Escape),
			)
		});
		let mid_up = ctx.input(|i| i.pointer.button_released(egui::PointerButton::Middle));
		if mid {
			if self.auto_anchor.is_some() {
				self.auto_anchor = None;
			} else if let Some(pp) = pos.filter(|pp| body.contains(*pp)) {
				self.auto_anchor = Some(pp);
				self.auto_since = Some(Instant::now());
			}
		} else if any_other {
			self.auto_anchor = None;
		} else if mid_up {
			if let (Some(a), Some(t)) = (self.auto_anchor, self.auto_since) {
				let moved = pos.map(|pp| (pp.y - a.y).abs() > 12.0).unwrap_or(false);
				if moved || t.elapsed().as_secs_f32() > 0.4 {
					self.auto_anchor = None;
				}
			}
		}
		if self.auto_anchor.is_none() {
			self.auto_since = None;
		}
		match (self.auto_anchor, pos) {
			(Some(a), Some(pp)) => {
				let dy = pp.y - a.y;
				let dead = 10.0;
				let dt = ctx.input(|i| i.stable_dt).min(0.05);
				if dy.abs() > dead { (dy - dead * dy.signum()) * 6.0 * dt } else { 0.0 }
			}
			_ => 0.0,
		}
	}

	/// Middle-button scrolling marks, shared by all programs (gui_common::autoscroll_marks).
	///
	/// Значки прокрутки колёсиком — общие для всех программ (gui_common::autoscroll_marks).
	fn auto_cursor(&self, ctx: &egui::Context, _v: f32) {
		if let Some(a) = self.auto_anchor {
			autoscroll_marks(ctx, a, 10.0);
		}
	}

	fn table(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect) {
		let p = self.pal;
		ui.painter().rect(rect, 12, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
		let inner = rect.shrink(1.0);
		let head_h = 34.0;
		let wfile = clamp_safe(self.col_file, 90.0, inner.width() * 0.4);
		let rest = inner.width() - wfile;
		let wen = clamp_safe(rest * self.col_split, 120.0, rest - 120.0);
		let wru = rest - wen;
		let xs = [inner.min.x, inner.min.x + wfile, inner.min.x + wfile + wen, inner.max.x];
		ui.painter().galley(Pos2::new(xs[0] + 12.0, inner.min.y + 11.0), ui.fonts(|f| f.layout_job(caps_job(tr("Файл", "File"), p.muted))), p.muted);
		let mut switch = None;
		for right in [false, true] {
			let c = right as usize;
			let x = xs[1 + c] + 12.0;
			if self.col_langs[c].len() > 1 && !self.col_lang[c].is_empty() {
				let cur = compare::prefer(right);
				let busy = self.loading.is_some();
				for (k, code) in self.col_langs[c].iter().copied().enumerate() {
					let label = compare::langs().iter().find(|t| t.0 == code).map(|t| t.1).unwrap_or(code);
					let r = Rect::from_min_size(Pos2::new(x + k as f32 * 40.0, inner.min.y + 6.0), Vec2::new(36.0, 22.0));
					if r.max.x > xs[2 + c] - 6.0 {
						break;
					}
					let on = cur == code;
					let resp = ui.interact(r, ui.id().with(("collang", c, k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
					let resp = match compare::langs().iter().find(|t| t.0 == code) {
						Some(t) => resp.on_hover_text(t.2),
						None => resp,
					};
					let fill = if on { p.sel } else if resp.hovered() && !busy { p.div2 } else { Color32::TRANSPARENT };
					ui.painter().rect(r, 6, fill, Stroke::new(1.0_f32, if on { p.accent } else { p.div }), StrokeKind::Inside);
					ui.painter().text(r.center(), Align2::CENTER_CENTER, label, f_semi(12.0), if on { p.accent } else { p.muted });
					if resp.clicked() && !on && !busy {
						switch = Some((right, code));
					}
				}
			} else {
				let t = if self.col_lang[c].is_empty() { tr("Яп, Англ, Рус", "JP, EN, RU") } else { lang_name_now(self.col_lang[c]) };
				ui.painter().galley(Pos2::new(x, inner.min.y + 11.0), ui.fonts(|f| f.layout_job(caps_job(t, p.muted))), p.muted);
			}
		}
		if let Some((right, code)) = switch {
			if let Some(d) = self.data.as_ref() {
				if self.file_sel > 0 {
					self.restore_file = d.files.keys().nth(self.file_sel - 1).cloned();
				}
				let row = self.selected.map(|i| (true, i)).or_else(|| (!self.rows.is_empty()).then_some((false, self.top_row)));
				if let Some((sel, i)) = row
					&& let Some(&k) = self.rows.get(i) {
						self.restore_row = Some((sel, d.pairs[k].file.clone(), d.pairs[k].id.clone()));
					}
			}
			let path = if right { self.ru.trim() } else { self.en.trim() }.to_string();
			self.settings.set(lang_key(right), &format!("{path}|{code}"));
			self.start_load(ctx);
		}
		let hy = inner.min.y + head_h;
		ui.painter().line_segment([Pos2::new(inner.min.x, hy), Pos2::new(inner.max.x, hy)], Stroke::new(1.0_f32, p.div));
		for (k, &x) in xs.iter().enumerate().take(3).skip(1) {
			let hr = Rect::from_min_max(Pos2::new(x - 4.0, inner.min.y), Pos2::new(x + 4.0, inner.max.y));
			let resp = ui.interact(hr, ui.id().with(("colsep", k)), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
			if resp.dragged() {
				let dx = resp.drag_delta().x;
				if k == 1 {
					self.col_file = clamp_safe(self.col_file + dx, 90.0, inner.width() * 0.4);
				} else {
					if rest > 0.0 {
						self.col_split = ((wen + dx) / rest).clamp(0.15, 0.85);
					}
				}
			}
		}
		let body = Rect::from_min_max(Pos2::new(inner.min.x, hy + 1.0), inner.max);
		let key = ((wen.round()) as u32, (wru.round()) as u32, p.dark, (self.zoom * 100.0).round() as u32);
		if key != self.layout_key {
			if self.layout_key != (0, 0, false, 0) && self.top_row > 0 && self.anchor.is_none() {
				self.anchor = Some((self.top_row, self.top_off));
			}
			self.layout_key = key;
			for l in &mut self.layouts {
				*l = None;
			}
			self.layout_next = 0;
		}
		let tw_en = wen - 24.0;
		let tw_ru = wru - 24.0;
		let n = self.rows.len();
		if self.data.is_none() || n == 0 {
			for &x in &xs[1..=2] {
				ui.painter().line_segment([Pos2::new(x, inner.min.y), Pos2::new(x, hy)], Stroke::new(1.0_f32, p.text.gamma_multiply(0.2)));
			}
			let msg = if self.loading.is_some() && self.search_pending {
				tr("Идёт загрузка — поиск выполнится, когда файлы загрузятся", "Loading — the search will run when the files are loaded")
			} else if self.loading.is_some() {
				tr("Загрузка…", "Loading…")
			} else if self.data.is_none() {
				tr("Укажите папки и нажмите «Загрузить»", "Set the folders and click “Load”")
			} else if self.searched {
				tr("Ничего не найдено", "Nothing found")
			} else {
				tr("Впишите слово и нажмите Enter", "Type a word and press Enter")
			};
			ui.painter().text(body.center(), Align2::CENTER_CENTER, msg, f_body(14.0), p.muted);
			return;
		}
		let budget = Instant::now();
		while self.layout_next < n && budget.elapsed().as_millis() < 25 {
			if self.layouts[self.layout_next].is_none() {
				let l = self.layout_row(ui, self.layout_next, tw_en, tw_ru);
				self.layouts[self.layout_next] = Some(l);
			}
			self.layout_next += 1;
		}
		if self.layout_next < n {
			ctx.request_repaint();
		}
		let est = 38.0;
		let auto_v = self.auto_scroll(ctx, body);
		let rows_rect = Rect::from_min_max(body.min, Pos2::new(body.max.x - BAR_W, body.max.y));
		let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rows_rect));
		child.set_clip_rect(rows_rect.intersect(ui.clip_rect()));
		let mut sa = egui::ScrollArea::vertical().id_salt("table").auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
		if let Some((a, d)) = self.anchor {
			if a >= n || self.scroll_to.is_some() || self.scroll_top || self.bar_set.contains_key("table") || auto_v != 0.0 || ctx.input(|i| i.raw_scroll_delta.y != 0.0) {
				self.anchor = None;
			} else {
				let off: f32 = self.layouts[..a].iter().map(|l| l.as_ref().map(|l| l.h).unwrap_or(est)).sum();
				sa = sa.vertical_scroll_offset(off + d);
				if self.layout_next >= a {
					self.anchor = None;
				}
			}
		}
		if let Some(o) = self.bar_set.remove("table") {
			sa = sa.vertical_scroll_offset(o);
		}
		if let Some(r) = self.scroll_to.take() {
			for k in 0..=r.min(n - 1) {
				if self.layouts[k].is_none() {
					let l = self.layout_row(ui, k, tw_en, tw_ru);
					self.layouts[k] = Some(l);
				}
			}
			let off: f32 = self.layouts[..r.min(n)].iter().map(|l| l.as_ref().map(|l| l.h).unwrap_or(est)).sum();
			sa = sa.vertical_scroll_offset((off - 60.0).max(0.0));
			self.scroll_top = false;
		} else if self.scroll_top {
			sa = sa.vertical_scroll_offset(0.0);
			self.scroll_top = false;
		}
		let heights: Vec<f32> = self.layouts.iter().map(|l| l.as_ref().map(|l| l.h).unwrap_or(est)).collect();
		let total_h: f32 = heights.iter().sum();
		let line_x = if total_h <= body.height() {
			child.set_clip_rect(body.intersect(ui.clip_rect()));
			body.max.x
		} else {
			rows_rect.max.x
		};
		let mut clicked: Option<(usize, usize, bool, bool)> = None;
		let mut hover_pos = None;
		let out = sa.show_viewport(&mut child, |ui, vp| {
			ui.set_min_height(total_h);
			ui.set_width(rows_rect.width());
			let origin = ui.min_rect().min;
			let mut y = 0.0;
			let mut first = true;
			for (i, &h) in heights.iter().enumerate().take(n) {
				if y + h < vp.min.y {
					y += h;
					continue;
				}
				if y > vp.max.y {
					break;
				}
				if first {
					self.top_row = i;
					self.top_off = (vp.min.y - y).max(0.0);
					first = false;
				}
				if self.layouts[i].is_none() {
					let l = self.layout_row(ui, i, tw_en, tw_ru);
					self.layouts[i] = Some(l);
				}
				let face = self.row_face(i).and_then(|c| self.face(ctx, c));
				let lay = self.layouts[i].as_ref().unwrap();
				let rr =Rect::from_min_size(Pos2::new(origin.x, origin.y + y), Vec2::new(rows_rect.width(), lay.h));
				let resp = ui.interact(rr, ui.id().with(("row", i)), Sense::click());
				let sel = self.selected == Some(i);
				let fill = Rect::from_min_max(rr.min, Pos2::new(rr.max.x, rr.max.y - 1.0));
				if sel {
					ui.painter().rect_filled(fill, 0, p.sel);
				} else if lay.ok == 1 {
					ui.painter().rect_filled(fill, 0, p.ok);
				}
				if resp.hovered() {
					ui.painter().rect_filled(Rect::from_min_size(rr.min, Vec2::new(3.0, rr.height())), 0, p.accent);
					hover_pos = Some(i);
				}
				let grid = Stroke::new(1.0_f32, p.text.gamma_multiply(0.3));
				ui.painter().line_segment([Pos2::new(rr.min.x, rr.max.y - 0.5), Pos2::new(line_x, rr.max.y - 0.5)], grid);
				for x in [rr.min.x + wfile, rr.min.x + wfile + wen] {
					ui.painter().line_segment([Pos2::new(x, rr.min.y), Pos2::new(x, rr.max.y)], grid);
				}
				let d = self.data.as_ref().unwrap();
				let pair = &d.pairs[self.rows[i]];
				let side = pair.ru.as_ref().or(pair.en.as_ref());
				let line = side.map(|s| s.line).unwrap_or(0);
				let fx = rr.min.x + 12.0;
				let face_w = if face.is_some() && wfile > FACE + 60.0 { FACE + 8.0 } else { 0.0 };
				if let (Some(t), true) = (&face, face_w > 0.0) {
					let r = Rect::from_min_size(Pos2::new(rr.min.x + wfile - 10.0 - FACE, (rr.center().y - 0.5 - FACE / 2.0).round()), Vec2::splat(FACE));
					ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
					ui.painter().rect_stroke(r, 4, Stroke::new(1.0_f32, p.text.gamma_multiply(0.35)), StrokeKind::Inside);
				}
				let fr = Rect::from_min_size(Pos2::new(fx, rr.min.y + 9.0), Vec2::new(wfile - 24.0 - face_w, 16.0));
				paint_text_clipped(ui, fr, &display_name(pair), f_mono(11.5), p.muted, Align2::LEFT_TOP);
				let where_ = if line > 0 { trf!("стр. {line}", "line {line}") } else { pair.id.clone() };
				ui.painter().text(Pos2::new(fx, rr.min.y + 26.0), Align2::LEFT_TOP, where_, f_mono(11.5), p.muted);
				if let Some(v) = self.row_voice(i) {
					let vr = Rect::from_min_size(Pos2::new(fx, rr.min.y + 43.0), Vec2::new(wfile - 24.0 - face_w, 16.0));
					let vresp = ui.interact(vr, ui.id().with(("voice", i)), Sense::hover());
					paint_text_clipped(ui, vr, &format!("♪ {v}"), f_body(11.5), p.accent, Align2::LEFT_TOP);
					vresp.on_hover_text(tr("Озвученная реплика: в игре звучит голос (номер файла озвучки)", "Voiced line: a voice plays in the game (voice file number)"));
				}
				let ex = rr.min.x + wfile + 12.0;
				let rx = rr.min.x + wfile + wen + 12.0;
				let en_clip = Rect::from_min_size(Pos2::new(ex - 2.0, rr.min.y), Vec2::new(wen - 20.0, rr.height())).intersect(ui.clip_rect());
				ui.painter().with_clip_rect(en_clip).galley(Pos2::new(ex, rr.min.y + 6.0), lay.en.clone(), p.text);
				let ru_clip = Rect::from_min_size(Pos2::new(rx - 2.0, rr.min.y), Vec2::new(wru - 20.0, rr.height())).intersect(ui.clip_rect());
				ui.painter().with_clip_rect(ru_clip).galley(Pos2::new(rx, rr.min.y + 6.0), lay.ru.clone(), p.text);
				for (g, list, origin_ru, ru_clip) in [(lay.en.clone(), lay.en_icons.clone(), Pos2::new(ex, rr.min.y + 6.0), en_clip), (lay.ru.clone(), lay.ru_icons.clone(), Pos2::new(rx, rr.min.y + 6.0), ru_clip)] {
					for (ci, sl, n) in list {
						let a = g.pos_from_ccursor(egui::text::CCursor::new(ci));
						let b = g.pos_from_ccursor(egui::text::CCursor::new(ci + sl));
						let w = if (b.min.y - a.min.y).abs() < 1.0 && b.min.x > a.min.x { b.min.x - a.min.x } else { 21.0 * self.zoom * self.btn.aspect(n) * sl as f32 };
						let cell = Rect::from_min_size(origin_ru + a.min.to_vec2(), Vec2::new(w, a.height())).shrink2(Vec2::new(1.0, 0.0));
						if let Some((tex, asp)) = self.btn.icon(ctx, n) {
							let h = (20.0 * self.zoom).min(cell.width() / asp).max(4.0);
							let r = Rect::from_center_size(cell.center(), Vec2::new(h * asp, h));
							ui.painter().with_clip_rect(ru_clip).image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
						}
					}
				}
				let col_of = |x: f32| if x < rr.min.x + wfile { 0 } else if x < rr.min.x + wfile + wen { 1 } else { 2 };
				if let Some(pos) = resp.interact_pointer_pos() {
					if resp.double_clicked() {
						clicked = Some((i, col_of(pos.x), true, false));
					} else if resp.clicked() {
						clicked = Some((i, col_of(pos.x), false, false));
					} else if resp.secondary_clicked() {
						clicked = Some((i, col_of(pos.x), false, true));
					}
				}
				y += h;
			}
		});
		let _ = hover_pos;
		for &x in &xs[1..=2] {
			ui.painter().line_segment([Pos2::new(x, inner.min.y), Pos2::new(x, inner.max.y)], Stroke::new(1.0_f32, p.text.gamma_multiply(0.2)));
		}
		if let Some((i, col, dbl, right)) = clicked {
			self.selected = Some(i);
			self.click_col = col;
			if dbl {
				self.open_inline(i, col);
			} else if right {
				let pos = ctx.input(|inp| inp.pointer.interact_pos()).unwrap_or_default();
				self.menu = Some((i, pos));
				self.inline = None;
			} else if self.inline.as_ref().map(|t| t.row != i || t.col != col).unwrap_or(false) {
				self.inline = None;
			}
		}
		if auto_v != 0.0 {
			let max_off = (out.content_size.y - out.inner_rect.height()).max(0.0);
			self.bar_set.insert("table", (out.state.offset.y + auto_v).clamp(0.0, max_off));
		}
		self.auto_cursor(ctx, auto_v);
		if let Some(o) = vbar(ui, &p, "table", Rect::from_min_max(Pos2::new(body.max.x - BAR_W + 2.0, body.min.y + 3.0), Pos2::new(body.max.x - 3.0, body.max.y - 3.0)), out.state.offset.y, out.content_size.y, out.inner_rect.height()) {
			self.bar_set.insert("table", o);
			self.auto_anchor = None;
			ctx.request_repaint();
		}
		if let Some(il) = self.inline.clone() {
			let mut y = body.min.y;
			let scroll = out.state.offset.y;
			for h in heights.iter().take(il.row) {
				y += h;
			}
			y -= scroll;
			let (cx, cw) = match il.col { 0 => (xs[0], wfile), 1 => (xs[1], wen), _ => (xs[2], wru) };
			let h = heights.get(il.row).copied().unwrap_or(est);
			let cell = Rect::from_min_size(Pos2::new(cx, y), Vec2::new(cw, h)).shrink(3.0);
			let fits = h > body.height() || (cell.min.y >= body.min.y - 1.0 && cell.max.y <= body.max.y + 1.0);
			if !fits {
				self.inline = None;
				return;
			}
			let mut close = false;
			let area = egui::Area::new(egui::Id::new("inline_cell")).order(egui::Order::Foreground).fixed_pos(cell.min).show(ctx, |ui| {
				egui::Frame::new()
					.fill(p.bg)
					.stroke(Stroke::new(1.0_f32, p.accent))
					.corner_radius(8)
					.inner_margin(egui::Margin::symmetric(8, 6))
					.shadow(egui::epaint::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(46) })
					.show(ui, |ui| {
						ui.set_width(cell.width() - 16.0);
						let mut t: &str = &il.text;
						let resp = ui.add(egui::TextEdit::multiline(&mut t).id(egui::Id::new("inline_te")).frame(false).font(if il.col == 0 { f_mono(12.5) } else { f_body(14.0 * self.zoom) }).desired_width(cell.width() - 16.0).desired_rows(1).margin(egui::Margin::ZERO));
						text_menu(&resp, egui::Id::new("inline_te"), &mut il.text.clone(), false);
						if !resp.has_focus() && !ui.input(|i| i.pointer.any_click()) {
							resp.request_focus();
						}
					});
			});
			let pos = ctx.input(|i| i.pointer.interact_pos());
			if ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) {
				close = true;
			}
			if ctx.input(|i| i.pointer.any_pressed())
				&& !ctx.memory(|m| m.any_popup_open())
				&& let Some(pp) = pos
					&& !area.response.rect.contains(pp) && clicked.map(|c| !c.2).unwrap_or(true) {
						close = true;
					}
			if close {
				self.inline = None;
			}
		}
	}

	fn context_menu(&mut self, ctx: &egui::Context) {
		if let Some((pair, pos)) = self.check_menu {
			match Self::menu_popup(&self.pal, ctx, "check_menu", pos, &[(tr("Открыть в сверке", "Open in Compare"), Some(0)), ("", None), (tr("Открыть файл слева", "Open the left file"), Some(1)), (tr("Открыть файл справа", "Open the right file"), Some(2))]) {
				Some(Some(0)) => {
					self.open_pair(pair);
					self.check_menu = None;
				}
				Some(Some(w)) => {
					self.open_pair_file(pair, w == 2);
					self.check_menu = None;
				}
				Some(None) => self.check_menu = None,
				None => {}
			}
		}
		let Some((row, _)) = self.menu else { return };
		let pos = self.menu.map(|m| m.1).unwrap_or_default();
		let items: [(&str, Option<u8>); 7] = [(tr("Показать имя слева", "Show the name on the left"), Some(6)), (tr("Показать имя справа", "Show the name on the right"), Some(7)), ("", None), (tr("Копировать имя файла", "Copy the file name"), Some(3)), ("", None), (tr("Открыть файл слева", "Open the left file"), Some(4)), (tr("Открыть файл справа", "Open the right file"), Some(5))];
		match Self::menu_popup(&self.pal, ctx, "row_menu", pos, &items) {
			Some(Some(w)) => {
				if w >= 6 {
					self.show_name(row, w == 7);
				} else if w >= 4 {
					self.open_file(row, w == 5);
				} else {
					self.copy(ctx, row, w);
				}
				self.menu = None;
			}
			Some(None) => self.menu = None,
			None => {}
		}
	}

	/// Popup menu: None means open with nothing chosen; Some(Some(n)) an item was chosen; Some(None) close
	/// (Esc, a click outside, scrolling). An item with None is a separator.
	///
	/// Всплывающее меню: None — открыто, ничего не выбрано; Some(Some(n)) — выбран пункт; Some(None) — закрыть
	/// (Esc, щелчок мимо, прокрутка). Пункт с None — разделитель.
	fn menu_popup(p: &Pal, ctx: &egui::Context, id: &str, pos: Pos2, items: &[(&str, Option<u8>)]) -> Option<Option<u8>> {
		if ctx.input(|i| i.smooth_scroll_delta.y != 0.0 || i.raw_scroll_delta.y != 0.0) {
			return Some(None);
		}
		let p = *p;
		let mut choice: Option<u8> = None;
		let area = egui::Area::new(egui::Id::new(id)).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
			egui::Frame::new()
				.fill(p.bg)
				.stroke(Stroke::new(1.0_f32, p.div))
				.corner_radius(10)
				.inner_margin(egui::Margin::same(5))
				.shadow(egui::epaint::Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(64) })
				.show(ui, |ui| {
					ui.set_min_width(250.0);
					for &(t, what) in items {
						match what {
							None => {
								let (r, _) = ui.allocate_exact_size(Vec2::new(250.0, 9.0), Sense::hover());
								ui.painter().line_segment([Pos2::new(r.min.x + 6.0, r.center().y), Pos2::new(r.max.x - 6.0, r.center().y)], Stroke::new(1.0_f32, p.div));
							}
							Some(w) => {
								let (r, resp) = ui.allocate_exact_size(Vec2::new(250.0, 30.0), Sense::click());
								if resp.hovered() {
									ui.painter().rect_filled(r, 7, p.sel);
								}
								ui.painter().text(Pos2::new(r.min.x + 14.0, r.center().y), Align2::LEFT_CENTER, t, f_body(13.0), p.text);
								if resp.clicked() {
									choice = Some(w);
								}
							}
						}
					}
				});
		});
		if choice.is_some() {
			return Some(choice);
		}
		if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
			return Some(None);
		}
		if ctx.input(|i| i.pointer.any_pressed()) {
			let pp = ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default();
			if !area.response.rect.contains(pp) {
				return Some(None);
			}
		}
		None
	}
}

impl eframe::App for App {
	fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
		fit_min_size(ctx, [960.0, 600.0]);
		theme_frame(ctx, &mut self.pal);
		relive(&mut self.load_status, &mut self.load_live);
		window_title(ctx, TITLE_LIBERL, TITLE_LIBERL_EN);
		self.show(ctx);
	}

	fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
		self.save_settings();
	}
}

impl App {
	pub fn on_exit_save(&mut self) {
		self.save_settings();
	}

	/// Draws the whole window.
	///
	/// Всё окно Сверки.
	pub fn show(&mut self, ctx: &egui::Context) {
		self.poll_load();
		let p = self.pal;
		if ctx.input(|i| i.key_pressed(egui::Key::F11)) || (self.fullscreen && ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.inline.is_none() && self.menu.is_none()) {
			self.fullscreen = !self.fullscreen;
			ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
		}
		let copy_req = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
		let editing = ctx.memory(|m| m.focused().is_some());
		if copy_req && !editing && self.inline.is_none()
			&& let Some(r) = self.selected {
				let what = match self.click_col { 0 => 3, 1 => 1, _ => 2 };
				self.copy(ctx, r, what);
			}
		if matches!(self.dialog, Dialog::None) && self.inline.is_none() && self.menu.is_none() && !self.hidden_open && !self.btn_open {
			let (f5, find, tab1, tab2) = ctx.input_mut(|i| {
				(
					i.key_pressed(egui::Key::F5),
					i.consume_key(egui::Modifiers::COMMAND, egui::Key::F),
					i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num1),
					i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num2),
				)
			});
			if f5 && self.loading.is_none() && self.can_load() {
				self.start_load(ctx);
			}
			if find {
				self.page = 0;
				ctx.memory_mut(|m| m.request_focus(egui::Id::new("search_field")));
			}
			if tab1 {
				self.page = 0;
			}
			if tab2 {
				self.page = 1;
			}
			let (zin, zout, zreset, zd) = ctx.input_mut(|i| {
				(
					i.consume_key(egui::Modifiers::COMMAND, egui::Key::Plus) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Equals),
					i.consume_key(egui::Modifiers::COMMAND, egui::Key::Minus),
					i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num0),
					i.zoom_delta(),
				)
			});
			if self.page == 0 {
				let mut z = self.zoom * zd;
				if zin {
					z += 0.1;
				}
				if zout {
					z -= 0.1;
				}
				if zreset {
					z = 1.0;
				}
				let z = z.clamp(0.7, 2.0);
				if (z - self.zoom).abs() > 0.001 {
					self.zoom = z;
					self.flash(&trf!("Масштаб текста: {:.0}%", "Text size: {:.0}%", z * 100.0));
				}
			}
		}
		if !crate::liberl_buttons::icons_root().is_dir() {
			data_warning(ctx, &p);
		}
		egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ctx, |ui| {
			let full = ui.max_rect();
			let x0 = full.min.x + 22.0;
			let w = full.width() - 44.0;
			let mut y = full.min.y + self.top_bar(ui, ctx, full) + 16.0;
			self.header(ui, ctx, x0, w, y);
			y += 16.0 + 5.0 + 36.0 + 14.0;
			let mismatch = if self.game_ok { None } else { self.data.as_ref().and_then(|d| d.game_warning.clone()) };
			if let Some(msg) = mismatch {
				let r = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x0 + w, full.max.y - 22.0));
				ui.painter().rect(r, 12, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.warn), StrokeKind::Inside);
				let c = r.center();
				ui.painter().text(Pos2::new(c.x, c.y - 52.0), Align2::CENTER_CENTER, tr("Файлы из разных игр", "Files from different games"), f_semi(20.0), p.warn);
				let mut job = egui::text::LayoutJob::single_section(
					trf!("{msg}\nСтроки не показаны: пары в них были бы неверными. Укажите файлы одной игры.", "{msg}\nThe lines are not shown: their pairs would be wrong. Set files from one game."),
					egui::TextFormat { font_id: f_body(14.0), color: p.text, line_height: Some(21.0), ..Default::default() },
				);
				job.wrap.max_width = (w - 80.0).min(760.0);
				job.halign = egui::Align::Center;
				let g = ui.fonts(|f| f.layout_job(job));
				ui.painter().galley(Pos2::new(c.x, c.y - 30.0), g, p.text);
				let br = Rect::from_center_size(Pos2::new(c.x, c.y + 50.0), Vec2::new(220.0, 36.0));
				let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(br));
				if small_button(&mut bu, &p, tr("Всё равно показать", "Show anyway"), Some("arrow-right"), 36.0, true, p.text).on_hover_text(tr("Если программа ошиблась с игрой", "If the program got the game wrong")).clicked() {
					self.game_ok = true;
				}
				return;
			}
			self.page_tabs(ui, x0, y);
			y += 34.0 + 12.0;
			if self.page == 1 {
				let r = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x0 + w, full.max.y - 18.0));
				self.checks_page(ui, ctx, r);
				return;
			}
			self.search_row(ui, x0, w, y);
			y += 42.0 + 12.0;
			y += self.options_row(ui, ctx, x0, w, y) + 16.0;
			self.result_row(ui, ctx, x0, w, y);
			y += 26.0 + 10.0;
			let mut trect = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x0 + w, full.max.y - 22.0));
			if self.chars.open {
				self.chars_panel(ui, ctx, Rect::from_min_max(trect.min, Pos2::new(trect.min.x + 300.0, trect.max.y)));
				trect.min.x += 312.0;
			}
			self.table(ui, ctx, trect);
		});
		self.context_menu(ctx);
		self.drag_and_drop(ctx);
		if self.btn_open {
			self.buttons_window(ctx);
		}
		if show_dialog(ctx, &p, tr("Сверка перевода", "Translation compare"), &mut self.dialog).is_some() {
			self.one_side = true;
			self.start_load(ctx);
		}
		if self.loading.is_some() {
			ctx.request_repaint_after(std::time::Duration::from_millis(100));
		}
	}
}

/// Settings key: which language is chosen for a column's folder ("path|code", the code from LANGS).
///
/// Ключ настроек: какой язык выбран для папки колонки («путь|код», код из LANGS).
fn lang_key(right: bool) -> &'static str {
	if right { "textlang_r" } else { "textlang_l" }
}

/// Text language of a column by its characters (kana and kanji: Japanese, Cyrillic: Russian, Latin: English); empty if there is no text.
///
/// Язык текста колонки по символам (кана и иероглифы — японский, кириллица — русский, латиница — английский);
/// пусто — текста нет.
fn side_lang(d: &compare::Data, right: bool) -> &'static str {
	let (mut jp, mut ru, mut en) = (0usize, 0usize, 0usize);
	for pair in d.pairs.iter().take(4000) {
		let Some(s) = (if right { &pair.ru } else { &pair.en }) else { continue };
		for ch in s.text.chars() {
			match ch {
				'\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' => jp += 1,
				'\u{0400}'..='\u{04ff}' => ru += 1,
				'a'..='z' | 'A'..='Z' => en += 1,
				_ => {}
			}
		}
	}
	if jp == 0 && ru == 0 && en == 0 {
		""
	} else if jp >= ru && jp * 4 >= en {
		tr("Японский", "Japanese")
	} else if ru >= en / 4 {
		tr("Русский", "Russian")
	} else {
		tr("Английский", "English")
	}
}

/// Path field with a separate Browse button on the right. Returns (the text changed, the button was clicked).
///
/// Поле пути и отдельная кнопка «Обзор» справа. Возвращает (изменился текст, нажата кнопка).
fn path_and_browse(ui: &mut egui::Ui, p: &Pal, id: &str, value: &mut String, rect: Rect, enabled: bool) -> (bool, bool) {
	let bw = small_button_width(ui, tr("Обзор", "Browse"), true);
	let frect = Rect::from_min_max(rect.min, Pos2::new(rect.max.x - bw - 8.0, rect.max.y));
	let mut r = ui.new_child(egui::UiBuilder::new().max_rect(frect));
	let ch = path_input(&mut r, p, id, value, frect.size(), tr("Папка с Яп/Англ/Рус файлами", "Folder with JP/EN/RU files"), enabled);
	let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(Pos2::new(frect.max.x + 8.0, rect.min.y), rect.max)));
	let cl = small_button(&mut bu, p, tr("Обзор", "Browse"), Some("folder-open"), rect.height(), enabled, p.text).clicked();
	(ch, cl)
}

/// Date of the program file (build date) as dd.mm.yyyy, UTC.
///
/// Дата файла программы (дата сборки) — дд.мм.гггг, UTC.
fn build_date() -> String {
	let Some(secs) = std::env::current_exe().ok().and_then(|e| std::fs::metadata(e).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64) else { return "—".into() };
	let z = secs.div_euclid(86400) + 719468;
	let era = z.div_euclid(146097);
	let doe = z - era * 146097;
	let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
	let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
	let mp = (5 * doy + 2) / 153;
	let d = doy - (153 * mp + 2) / 5 + 1;
	let m = if mp < 10 { mp + 3 } else { mp - 9 };
	let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
	format!("{d:02}.{m:02}.{y}")
}

/// File name for the File column, by the pair key.
///
/// Имя файла для столбца «Файл» — по ключу.
fn display_name(p: &compare::Pair) -> String {
	p.file.rsplit('/').next().unwrap_or(&p.file).to_string()
}

pub fn app_icon() -> egui::IconData {
	icon_from(include_bytes!("icons/liberl_compare.png"))
}

/// Starts the LiberlCompare window.
///
/// Сверка Sky (LiberlCompare).
pub fn run_main() {
	let title = TITLE_LIBERL.to_string();
	let opts = eframe::NativeOptions {
		viewport: egui::ViewportBuilder::default().with_title(&title).with_inner_size([1180.0, 800.0]).with_min_inner_size([960.0, 600.0]).with_drag_and_drop(true).with_icon(app_icon()),
		centered: true,
		..Default::default()
	};
	if let Err(e) = eframe::run_native(&title, opts, Box::new(|cc| Ok(Box::new(App::new(cc))))) {
		eprintln!("{e}");
	}
}

#[derive(Default)]
struct Chars {
	open: bool,
	/// search by name, ID or model (chr0000_c15)
	///
	/// поиск по имени, ID или модели (chr0000_c15)
	q: String,
	sel: Option<u32>,
	list: Vec<CharRow>,
	/// which data the list was built for (number of rows and the game)
	///
	/// для каких данных собран список (число строк и игра)
	list_for: (usize, &'static str),
	/// hide characters without a portrait
	///
	/// скрыть в списке персонажей без портрета
	only_faces: bool,
	name_q: String,
}

struct CharRow {
	/// ID of the row (the ID with the most lines among the merged ones)
	///
	/// ID строки (ID с наибольшим числом реплик среди объединённых)
	id: u32,
	/// all IDs of the character: t_name records with the same name, merged into one row;
	/// each line in the table keeps its own portrait (another outfit, another portrait)
	///
	/// все ID персонажа — записи t_name с тем же именем, объединённые в одну строку;
	/// портрет в таблице у каждой реплики остаётся свой (другая одежда — другой портрет)
	ids: Vec<u32>,
	lines: usize,
	model: String,
	name: String,
	/// portrait file and atlas cell; None if there is no portrait
	///
	/// файл портрета и клетка атласа; None — портрета нет
	face: Option<(u32, String)>,
}


impl App {
	/// List of the current game's speakers: ID, number of lines (scenes + t_active_voice), model and name from names.tsv, portrait.
	///
	/// Список говорящих текущей игры: ID, число реплик (сцены + t_active_voice), модель и имя из names.tsv, портрет.
	fn chars_build(&mut self) {
		let Some(d) = self.data.as_ref() else {
			self.chars.list.clear();
			return;
		};
		let dir = Self::face_pack();
		if self.chars.list_for == (d.pairs.len(), dir) {
			return;
		}
		let t = cal_tables(dir);
		let mut n: HashMap<u32, usize> = HashMap::new();
		let mut actor: HashMap<u32, (String, String)> = HashMap::new();
		for p in &d.pairs {
			if let Some(id) = Self::row_who(p) {
				*n.entry(id).or_default() += 1;
				if !t.names.contains_key(&id) {
					let model = row_skin(t, p).unwrap_or("").to_string();
					let e = actor.entry(id).or_default();
					if e.0.is_empty() && !model.is_empty() {
						e.0 = model;
					}
					let shown = p.shown.trim();
					if e.1.is_empty() && !shown.is_empty() && !shown.chars().all(|c| c == '?') {
						e.1 = shown.to_string();
					}
				}
			}
		}
		let text = |f: &str| crate::liberl_buttons::pack::get(&format!("{dir}/{f}")).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
		let mut names: HashMap<u32, (String, String)> = HashMap::new();
		for l in text("names.tsv").lines() {
			let c: Vec<&str> = l.split('\t').collect();
			if let (3, Ok(id)) = (c.len(), c[0].parse()) {
				names.insert(id, (c[1].to_string(), c[2].to_string()));
			}
		}
		let mut faces: HashMap<u32, (u32, String)> = HashMap::new();
		for l in text("portraits.tsv").lines() {
			let c: Vec<&str> = l.split('\t').collect();
			if let (3, Ok(id), Ok(cell)) = (c.len(), c[0].parse(), c[1].parse()) {
				faces.insert(id, (cell, c[2].to_string()));
			}
		}
		let mut list: Vec<CharRow> = n
			.into_iter()
			.map(|(id, lines)| {
				if let Some((model, name)) = names.get(&id).cloned() {
					return CharRow { id, ids: vec![id], lines, model, name, face: faces.get(&id).cloned() };
				}
				let (model, shown) = actor.get(&id).cloned().unwrap_or_default();
				let m = t.models.get(&model);
				let name = if !shown.is_empty() {
					trf!("{shown} (сцена)", "{shown} (scene)")
				} else if let Some((_, mn)) = m {
					trf!("{mn} (сцена)", "{mn} (scene)")
				} else if id == 65535 {
					tr("Система", "System").into()
				} else {
					tr("(нет в character_models)", "(not in character_models)").into()
				};
				let face = m.and_then(|x| x.0).map(|c| (c, model.clone()));
				CharRow { id, ids: vec![id], lines, model, name, face }
			})
			.collect();
		list.sort_by(|a, b| b.lines.cmp(&a.lines).then(a.id.cmp(&b.id)));
		let merge: std::collections::HashSet<String> = text("merge.tsv").lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
		let mut merged: Vec<CharRow> = Vec::new();
		let mut at: HashMap<String, usize> = HashMap::new();
		for r in list {
			let key = r.name.clone();
			match at.get(&key) {
				Some(&k) if merge.contains(&key) => {
					let m = &mut merged[k];
					m.ids.push(r.id);
					m.lines += r.lines;
					if !r.model.is_empty() && !m.model.split(", ").any(|x| x == r.model) {
						m.model = if m.model.is_empty() { r.model } else { format!("{}, {}", m.model, r.model) };
					}
					if m.face.is_none() {
						m.face = r.face;
					}
				}
				_ => {
					at.insert(key, merged.len());
					merged.push(r);
				}
			}
		}
		self.chars.list = merged;
		self.chars.list_for = (d.pairs.len(), dir);
		let keep = self.chars.sel.and_then(|id| self.chars.list.iter().find(|r| r.ids.contains(&id)).map(|r| r.id));
		self.chars.sel = None;
		if keep.is_some() {
			self.chars_select(keep);
			self.apply_restore_row();
		}
		self.restore_row = None;
	}

	/// All IDs of the selected Characters row (a merged character has several).
	///
	/// Все ID выбранной строки «Персонажей» (у объединённого персонажа их несколько).
	fn char_ids(&self, id: u32) -> Vec<u32> {
		self.chars.list.iter().find(|r| r.id == id).map(|r| r.ids.clone()).unwrap_or_else(|| vec![id])
	}

	fn chars_name_search(&mut self, q: String) {
		let was = !self.chars.name_q.is_empty();
		self.chars.name_q.clear();
		let Some(d) = self.data.as_ref() else { return };
		let rows: Vec<usize> = if q.chars().count() < 3 {
			Vec::new()
		} else {
			(0..d.pairs.len())
				.filter(|&i| {
										let p = &d.pairs[i];
					let (e, r) = line_names(p);
					e.to_lowercase().contains(&q) || r.to_lowercase().contains(&q)
				})
				.collect()
		};
		if rows.is_empty() {
			if was {
				self.chars_select(None);
			}
			if q.chars().count() >= 3 {
				self.chars.name_q = q;
			}
			return;
		}
		self.chars.sel = None;
		let (c, shown) = (rows.len(), self.chars.q.trim().to_string());
		self.found = Some(lang_text(move || format!("«{shown}»: {}", plural(c, tr("реплика", "line"), tr("реплики", "lines"), tr("реплик", "lines")))));
		self.total = rows.len();
		self.rows = rows;
		self.searched = true;
		self.chars.name_q = q;
		self.file_sel = 0;
		self.chip = None;
		self.selected = None;
		self.inline = None;
		self.scroll_top = true;
		self.reset_layouts();
	}

	/// Shows all lines of a character (None clears the selection).
	///
	/// Показать все реплики персонажа (None — снять выбор).
	fn chars_select(&mut self, id: Option<u32>) {
		self.chars.sel = id;
		if id.is_some() && !self.search.trim().is_empty() {
			self.search.clear();
			self.query.clear();
			self.terms = Default::default();
		} else if id.is_none() && !self.search.trim().is_empty() && self.data.is_some() && self.loading.is_none() {
			self.do_search();
			return;
		}
		let Some(d) = self.data.as_ref() else { return };
		match id {
			Some(id) => {
				let ids = self.char_ids(id);
				let all: Vec<usize> = (0..d.pairs.len()).filter(|&i| Self::row_who(&d.pairs[i]).is_some_and(|w| ids.contains(&w))).collect();
				let name = self.chars.list.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
				let (c, ids_s, name) = (all.len(), ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", "), name.clone());
				self.found = Some(lang_text(move || format!("{name} (ID {ids_s}): {}", plural(c, tr("реплика", "line"), tr("реплики", "lines"), tr("реплик", "lines")))));
				self.total = all.len();
				self.rows = all;
				self.searched = true;
			}
			None => {
				self.rows.clear();
				self.found = None;
				self.total = 0;
				self.searched = false;
			}
		}
		self.file_sel = 0;
		self.chip = None;
		self.selected = None;
		self.inline = None;
		self.scroll_top = true;
		self.reset_layouts();
	}

	fn chars_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect) {
		let p = self.pal;
		self.chars_build();
		ui.painter().rect(rect, 10, p.surface, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
		let inner = rect.shrink(10.0);
		let sr = Rect::from_min_size(inner.min, Vec2::new(inner.width(), 32.0));
		ui.painter().rect(sr, 8, p.bg, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
		let mut c = ui.new_child(egui::UiBuilder::new().max_rect(sr.shrink2(Vec2::new(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
		let hint = tr("Имя, ID или chr0000_c15", "Name, ID or chr0000_c15");
		let qr = c.add(egui::TextEdit::singleline(&mut self.chars.q).id(egui::Id::new("chars_q")).frame(false).font(f_body(13.0)).hint_text(egui::RichText::new(hint).color(p.muted)).desired_width(sr.width() - 20.0).margin(egui::Margin::ZERO));
		text_menu(&qr, egui::Id::new("chars_q"), &mut self.chars.q, true);
		let cr = Rect::from_min_size(Pos2::new(inner.min.x, sr.max.y + 6.0), Vec2::new(inner.width(), 22.0));
		let mut cc = ui.new_child(egui::UiBuilder::new().max_rect(cr).layout(egui::Layout::left_to_right(egui::Align::Center)));
		checkbox(&mut cc, &p, &mut self.chars.only_faces, tr("Только с портретом", "Only with a portrait"), 16.0, f_body(12.5));
		let nq = self.chars.q.trim().to_lowercase();
		if nq != self.chars.name_q {
			self.chars_name_search(nq);
		}
		let q = self.chars.q.trim().to_lowercase();

		let shown: Vec<usize> = (0..self.chars.list.len())
			.filter(|&k| {
				let r = &self.chars.list[k];
				(!self.chars.only_faces || r.face.is_some())
					&& (q.is_empty()
					|| r.name.to_lowercase().contains(&q)
					|| self.row_pairs(r.id).iter().any(|(e, ru, _)| e.to_lowercase().contains(&q) || ru.to_lowercase().contains(&q))
					|| r.model.to_lowercase().contains(&q)
					|| r.ids.iter().any(|i| i.to_string() == q)
					|| r.face.as_ref().is_some_and(|f| f.1.to_lowercase().contains(&q)))
			})
			.collect();
		let tex: Vec<Option<egui::TextureHandle>> = shown.iter().map(|&k| self.chars.list[k].face.as_ref().map(|f| f.0)).collect::<Vec<_>>().into_iter().map(|c| c.and_then(|c| self.face(ctx, c))).collect();
		let lr = Rect::from_min_max(Pos2::new(inner.min.x, cr.max.y + 6.0), inner.max);
		let sel_pairs = self.chars.sel.map(|id| self.row_pairs(id)).unwrap_or_default();
		let mut pick = None;
		let mut lu = ui.new_child(egui::UiBuilder::new().max_rect(lr));
		egui::ScrollArea::vertical().id_salt("chars_list").auto_shrink([false, false]).show(&mut lu, |ui| {
			for (j, &k) in shown.iter().enumerate() {
				let r = &self.chars.list[k];
				let sel = self.chars.sel == Some(r.id);
				let extra = if sel && !sel_pairs.is_empty() { sel_pairs.len() as f32 * 18.0 + 8.0 } else { 0.0 };
				let (row, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 74.0 + extra), Sense::click());
				if sel {
					ui.painter().rect_filled(row, 6, p.sel);
				} else if resp.hovered() {
					ui.painter().rect_filled(row, 6, p.div2);
				}
				let fr = Rect::from_min_size(Pos2::new(row.min.x + 4.0, row.min.y + 5.0), Vec2::splat(64.0));
				match &tex[j] {
					Some(t) => {
						ui.painter().image(t.id(), fr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
					}
					None => {
						ui.painter().rect(fr, 6, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
					}
				}
				if tex[j].is_some() {
					ui.painter().rect_stroke(fr, 4, Stroke::new(1.0_f32, p.text.gamma_multiply(0.35)), StrokeKind::Inside);
				}
				let tx = fr.max.x + 8.0;
				let tw = row.max.x - tx - 4.0;
				paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx + 4.0, row.min.y + 13.0), Vec2::new(tw - 4.0, 27.0)), &r.name, f_body(17.0), p.text, Align2::LEFT_TOP);
				paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx + 4.0, row.min.y + 38.0), Vec2::new(tw - 4.0, 18.0)), &plural(r.lines, tr("реплика", "line"), tr("реплики", "lines"), tr("реплик", "lines")), f_body(14.0), p.muted, Align2::LEFT_TOP);
				if sel {
					let (x0, x1) = (tx + 4.0, row.max.x - 8.0);
					for (m, (e, ru, c)) in sel_pairs.iter().enumerate() {
						let y = row.min.y + 76.0 + m as f32 * 18.0;
						let cnt = c.to_string();
						let cw = ui.painter().layout_no_wrap(cnt.clone(), f_mono(11.5), p.muted).size().x;
						let dash = |s: &String| if s.is_empty() { "—".to_string() } else { s.clone() };
						paint_text_clipped(ui, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(x1 - x0 - cw - 8.0, 18.0)), &format!("{} → {}", dash(e), dash(ru)), f_body(12.5), p.text, Align2::LEFT_TOP);
						ui.painter().text(Pos2::new(x1, y + 1.0), Align2::RIGHT_TOP, cnt, f_mono(11.5), p.muted);
					}
				}
				if resp.clicked() {
					pick = Some(r.id);
				}
			}
		}).middle_scroll(&lu);
		if let Some(id) = pick {
			self.chars_select(if self.chars.sel == Some(id) { None } else { Some(id) });
		}
	}
}

fn line_names(p: &compare::Pair) -> (String, String) {
	let side = |x: &Option<compare::Side>| x.as_ref().filter(|x| x.tag.is_empty()).map(|x| x.name.clone()).unwrap_or_default();
	(side(&p.en), side(&p.ru))
}

fn read_set(path: &std::path::Path, lower: bool) -> HashSet<String> {
	std::fs::read_to_string(path)
		.map(|s| s.lines().map(|l| l.trim_start_matches('\u{feff}').trim_end()).filter(|l| !l.trim().is_empty() && !l.starts_with('#')).map(|l| if lower { l.to_lowercase() } else { l.to_string() }).collect())
		.unwrap_or_default()
}

fn write_set(path: &std::path::Path, head: &str, set: &HashSet<String>) -> Result<(), String> {
	let mut v: Vec<&String> = set.iter().collect();
	v.sort();
	let mut s = format!("\u{feff}# {head}\r\n");
	for x in v {
		s.push_str(x);
		s.push_str("\r\n");
	}
	if let Some(d) = path.parent() {
		let _ = std::fs::create_dir_all(d);
	}
	std::fs::write(path, s).map_err(|e| format!("{}: {e}", path.display()))
}

fn kinds() -> [(&'static str, &'static str); 2] {
	[("json", tr("диалоги .json", "dialogues .json")), ("xlsx", tr("таблицы .xlsx", "tables .xlsx"))]
}

const CATS_EN: [(&str, &str); 4] = [
	("Control codes", "Color <C…>/</C>, codes {11}{…}, {16}, {7}, tags <K>, <E…>, <B>… don't match the original. And a broken line break: \\ without n."),
	("Not translated", "A scene line is left untranslated completely or partly (English or Japanese text). For the Japanese and English pair, Japanese text is searched in the English files. Tables and interface aren't checked. Identical texts are grouped into one line, the count is in brackets."),
	("Substitutions", "%d, %s, %.1f… — places where the game inserts a number or a name: the translation doesn't have as many of them as the original. The game will show the wrong thing or crash."),
	("No translation", "The line exists in the original (English or Japanese) but not in the Russian files — Compare shows «— empty —» on the right. Tables are checked too. A whole file missing — one line per file."),
];

fn cat_title(c: usize) -> &'static str {
	if ui_en() { CATS_EN[c].0 } else { checks::CATS[c].0 }
}

fn cat_desc_ui(c: usize) -> &'static str {
	if ui_en() {
		CATS_EN[c].1
	} else {
		checks::cat_desc(c)
	}
}

fn sec_ui(ru: &str) -> String {
	checks::CATS.iter().position(|c| c.0 == ru).map(|c| cat_title(c).to_string()).unwrap_or_else(|| ru.to_string())
}

fn kind_label(k: usize) -> &'static str {
	const EN: [&str; 2] = ["dialogue .json", "tables .xlsx"];
	if ui_en() { EN[k] } else { kinds()[k].1 }
}

fn what_ui(s: &str) -> String {
	if !ui_en() {
		return s.to_string();
	}
	const MAP: [(&str, &str); 9] = [
		("\\ без n — диалог дальше не пойдёт", "\\ without n — the dialogue won't continue"),
		("\\n текстом — вместо переноса в игре будет «\\n»", "\\n as text — the game will show «\\n» instead of a line break"),
		("«\\» посреди строки — в игре будет виден", "«\\» in the middle of a line — it will be visible in the game"),
		("обрывок кода (x01…) — вероятно, сломанный {x01}", "code fragment (x01…) — probably a broken {x01}"),
		("служебное имя изменено — игра его не найдёт", "service name changed — the game won't find it"),
		("знаки потеряны: ", "signs lost: "),
		("знаки лишние: ", "extra signs: "),
		("потеряно: ", "lost: "),
		("лишнее: ", "extra: "),
	];
	let mut t = s.to_string();
	for (ru, en) in MAP {
		t = t.replace(ru, en);
	}
	if let Some(n) = t.strip_prefix(tr("в русском нет всего файла (", "the whole file is missing in Russian (")).and_then(|x| x.strip_suffix(tr(" строк)", " lines)"))) {
		t = format!("the whole file is missing in Russian ({n} lines)");
	}
	t
}

/// File type: 0 is .json, 1 .xlsx.
///
/// Тип файла: 0 — .json, 1 — .xlsx.
fn kind_of(path: &str) -> usize {
	let l = path.to_lowercase();
	if l.contains(".xlsx") || l.contains(".tbl") { 1 } else { 0 }
}

/// Row of the Checks list: one finding or a group of identical untranslated texts.
///
/// Строка списка «Проверок»: одна находка или группа одинаковых непереведённых текстов.
struct Row {
	cat: usize,
	/// first pair (for Open in Compare); NO_PAIR if the file could not be read
	///
	/// первая пара (для «Открыть в сверке»); NO_PAIR — файл не прочитался
	pair: usize,
	count: usize,
	what: String,
	en: String,
	ru: String,
	file: String,
	files: String,
	line: usize,
	kind: usize,
	key: String,
}

impl App {
	fn page_tabs(&mut self, ui: &mut egui::Ui, x0: f32, y: f32) {
		let p = self.pal;
		let mut tx = x0;
		let n_err = if self.report.is_some() { Some(self.visible_rows().iter().filter(|x| checks::CATS[x.cat].2 == 0).count()) } else { None };
		for (i, t) in [tr("Сверка", "Compare"), tr("Проверки", "Checks")].iter().enumerate() {
			let label = if i == 1 { match n_err { Some(n) if n > 0 => trf!("Проверки · ошибок {n}", "Checks · {n} errors"), _ => t.to_string() } } else { t.to_string() };
			let lw = ui.fonts(|f| f.layout_no_wrap(label.clone(), f_semi(14.0), p.text).size().x);
			let tw = lw + 28.0 + 22.0;
			let r = Rect::from_min_size(Pos2::new(tx, y), Vec2::new(tw, 34.0));
			let resp = ui.interact(r, ui.id().with(("page", i)), Sense::click());
			resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, self.page == i, *t));
			if self.page == i {
				ui.painter().rect_filled(r, 8, p.sel);
			} else if resp.hovered() {
				ui.painter().rect_filled(r, 8, p.div2);
			}
			let c = if self.page == i { p.text } else { p.muted };
			paint_icon(ui, if i == 0 { "columns" } else { "check" }, Rect::from_center_size(Pos2::new(r.min.x + 14.0 + 8.0, r.center().y), Vec2::splat(16.0)), c);
			ui.painter().text(Pos2::new(r.min.x + 14.0 + 22.0, r.center().y), Align2::LEFT_CENTER, &label, f_semi(14.0), c);
			if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
				self.page = i;
				self.auto_anchor = None;
			}
			tx += tw + 6.0;
		}
	}

	/// All rows of the list (without hidden ones): service codes one by one, untranslated text grouped by identical texts.
	///
	/// Все строки списка (без скрытых): коды — по одной, непереведённое — группами одинаковых текстов.
	fn rows_all(&self, r: &checks::Report) -> Vec<Row> {
		let Some(d) = self.data.as_ref() else { return Vec::new() };
		let mut out = Vec::new();
		let mut groups: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
		for f in &r.findings {
			if f.pair == checks::NO_PAIR {
				let key = format!("Служебные коды\tфайл\t{}", f.what);
				let (path, err) = f.what.split_once(": ").unwrap_or(("", f.what.as_str()));
				let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
				let line = err.split(" at line ").nth(1).and_then(|x| x.split_whitespace().next()).and_then(|x| x.parse().ok()).unwrap_or(0);
				let what = if err.contains("escape") { tr("файл не читается: «\\» без n или другой неверный «\\»", "file can't be read: «\\» without n or another wrong «\\»").to_string() } else { trf!("файл не читается: {err}", "file can't be read: {err}") };
				let ru = if line > 0 { trf!("Строка {line} в {name}. Пока ошибка не исправлена, файл не попадёт ни в сверку, ни в игру.", "Line {line} in {name}. Until the error is fixed, the file won't get into Compare or into the game.") } else { path.to_string() };
				out.push(Row { cat: f.cat, pair: f.pair, count: 1, what, en: String::new(), ru, file: name, files: String::new(), line, kind: kind_of(&f.what), key });
				continue;
			}
			let pr = &d.pairs[f.pair];
			let en = pr.en.as_ref().map(|s| s.text.clone()).unwrap_or_default();
			let ru = pr.ru.as_ref().map(|s| s.text.clone()).unwrap_or_default();
			let line = pr.ru.as_ref().map(|s| s.line).unwrap_or(0);
			let kind = kind_of(&pr.file);
			if f.cat == checks::CAT_UNTR {
				let shown = if f.what.is_empty() { &en } else { &ru };
				let t = shown.trim().to_string();
				if let Some(&gi) = groups.get(&format!("{kind}\t{t}")) {
					let g: &mut Row = &mut out[gi];
					g.count += 1;
					let name = display_name(pr);
					if !g.files.split(", ").any(|x| x == name) && g.files.matches(", ").count() < 3 {
						g.files.push_str(", ");
						g.files.push_str(&name);
					}
					continue;
				}
				groups.insert(format!("{kind}\t{t}"), out.len());
				out.push(Row { cat: f.cat, pair: f.pair, count: 1, what: String::new(), en: compare::clean(shown, false), ru: compare::clean(&ru, false), file: display_name(pr), files: display_name(pr), line, kind, key: format!("Не переведено\t\t{t}") });
			} else {
				out.push(Row { cat: f.cat, pair: f.pair, count: 1, what: what_ui(&f.what), en: compare::clean(&en, false), ru: compare::clean(&ru, false), file: display_name(pr), files: String::new(), line, kind, key: format!("{}\t{}\t{}", checks::CATS[f.cat].0, pr.file, pr.id) });
			}
		}
		out
	}

	fn rows_for(&self, r: &checks::Report) -> Vec<Row> {
		self.rows_all(r).into_iter().filter(|x| !self.ignored.contains(&x.key)).collect()
	}

	/// Rows of the list without hidden ones, from the cache (recomputing them every frame was slow on large projects).
	///
	/// Строки списка без скрытых — из кэша (пересчёт каждый кадр тормозил на больших проектах).
	fn visible_rows(&mut self) -> std::rc::Rc<Vec<Row>> {
		if self.rows_en != ui_en() {
			self.rows_en = ui_en();
			self.rows_cache = None;
			self.rows_all_cache = None;
		}
		if self.rows_cache.is_none() {
			let v = match &self.report {
				Some(r) => self.rows_for(r),
				None => Vec::new(),
			};
			self.rows_cache = Some(std::rc::Rc::new(v));
		}
		self.rows_cache.clone().unwrap_or_default()
	}

	fn run_checks(&mut self) {
		if let Some(d) = self.data.as_ref() {
			self.report = Some(checks::run(d));
		}
		self.rows_cache = None;
		self.rows_all_cache = None;
	}

	/// Export to Excel: the visible findings (respecting the file type filter), one sheet per section.
	/// This is the only file the program writes, and only on this button.
	///
	/// «Выгрузить в Excel»: видимые находки (с учётом фильтра типов файлов) — по листу на раздел.
	/// Сверка пишет только этот файл и только по кнопке.
	fn export_checks(&mut self, rows: &[Row]) {
		let start = self.en_dir().display().to_string();
		let Some(path) = save_file(&start, tr("Выгрузить проверки в Excel", "Export the checks to Excel"), tr("Проверки.xlsx", "Checks.xlsx"), tr("Книга Excel", "Excel workbook"), &["xlsx"]) else { return };
		let kinds = self.kinds;
		let data = self.data.as_ref();
		let res = (|| -> Result<usize, rust_xlsxwriter::XlsxError> {
			use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};
			let cut = |s: &str| -> String { s.chars().take(32000).collect() };
			let head = Format::new().set_bold().set_background_color(Color::RGB(0xDDEBF7));
			let hit = Format::new().set_text_wrap().set_align(FormatAlign::Top).set_background_color(Color::RGB(0xFFF2CC));
			let ctx_f = Format::new().set_text_wrap().set_align(FormatAlign::Top).set_font_color(Color::RGB(0x808080));
			const AROUND: usize = 5;
			let raw = |s: &Option<compare::Side>| s.as_ref().map(|s| s.text.clone()).unwrap_or_default();
			let line_of = |p: &compare::Pair| p.ru.as_ref().or(p.en.as_ref()).map(|s| s.line).unwrap_or(0);
			let mut wb = Workbook::new();
			let mut n = 0;
			for c in 0..checks::CATS.len() {
				let title = &cat_title(c);
				let items: Vec<&Row> = rows.iter().filter(|x| x.cat == c && kinds[x.kind]).collect();
				if items.is_empty() {
					continue;
				}
				let ws = wb.add_worksheet();
				ws.set_name(*title)?;
				for (k, h) in [tr("Файл", "File"), tr("Строка", "Line"), tr("Что не так", "What's wrong"), tr("Яп, Англ, Рус", "JP, EN, RU"), tr("Яп, Англ, Рус", "JP, EN, RU"), tr("Повторов", "Repeats"), tr("Где ещё", "Where else")].iter().enumerate() {
					ws.write_string_with_format(0, k as u16, *h, &head)?;
				}
				for (k, w) in [22.0, 8.0, 40.0, 60.0, 60.0, 10.0, 40.0].iter().enumerate() {
					ws.set_column_width(k as u16, *w)?;
				}
				ws.set_freeze_panes(1, 0)?;
				let mut r = 1u32;
				for it in items.iter() {
					let range = data.filter(|_| it.pair != checks::NO_PAIR).and_then(|d| {
						let file = &d.pairs.get(it.pair)?.file;
						let &(a, b) = d.files.get(file)?;
						Some((d, it.pair.saturating_sub(AROUND).max(a), (it.pair + AROUND + 1).min(b)))
					});
					match range {
						Some((d, a, b)) => {
							for k in a..b {
								let p = &d.pairs[k];
								let me = k == it.pair;
								let f = if me { &hit } else { &ctx_f };
								ws.write_string_with_format(r, 0, cut(&it.file), f)?;
								ws.write_number_with_format(r, 1, line_of(p) as f64, f)?;
								ws.write_string_with_format(r, 2, if me { cut(&it.what) } else { String::new() }, f)?;
								ws.write_string_with_format(r, 3, cut(&raw(&p.en)), f)?;
								ws.write_string_with_format(r, 4, cut(&raw(&p.ru)), f)?;
								if me {
									ws.write_number_with_format(r, 5, it.count as f64, f)?;
									ws.write_string_with_format(r, 6, cut(&it.files), f)?;
								}
								r += 1;
							}
						}
						None => {
							ws.write_string_with_format(r, 0, cut(&it.file), &hit)?;
							ws.write_number_with_format(r, 1, it.line as f64, &hit)?;
							ws.write_string_with_format(r, 2, cut(&it.what), &hit)?;
							ws.write_string_with_format(r, 3, cut(&it.en), &hit)?;
							ws.write_string_with_format(r, 4, cut(&it.ru), &hit)?;
							ws.write_number_with_format(r, 5, it.count as f64, &hit)?;
							ws.write_string_with_format(r, 6, cut(&it.files), &hit)?;
							r += 1;
						}
					}
					r += 1;
					n += 1;
				}
			}
			wb.save(&path)?;
			Ok(n)
		})();
		match res {
			Ok(n) => self.flash(&trf!("Выгружено находок: {n}", "Findings exported: {n}")),
			Err(e) => self.dialog = Dialog::Info(trf!("Не удалось записать {}:\n{e}\n\nФайл открыт в Excel? Закройте его и повторите.", "Could not write {}:\n{e}\n\nIs the file open in Excel? Close it and try again.", path.display())),
		}
	}

	/// All rows of the Checks tab including hidden ones, from the cache.
	///
	/// Все строки «Проверок» вместе со скрытыми — из кэша.
	fn all_rows(&mut self) -> std::rc::Rc<Vec<Row>> {
		if self.rows_all_cache.is_none() {
			let v = match &self.report {
				Some(r) => self.rows_all(r),
				None => Vec::new(),
			};
			self.rows_all_cache = Some(std::rc::Rc::new(v));
		}
		self.rows_all_cache.clone().unwrap_or_default()
	}

	/// Opens a row in Compare: its whole file, with the row selected and visible.
	///
	/// Открыть строку в сверке: весь её файл, строка выделена и видна.
	fn open_pair(&mut self, idx: usize) {
		let Some(d) = self.data.as_ref() else { return };
		let p = &d.pairs[idx];
		let Some(&(a, b)) = d.files.get(&p.file) else { return };
		let name = display_name(p);
		let file_sel = d.files.keys().position(|k| *k == p.file).map(|n| n + 1).unwrap_or(0);
		self.rows = (a..b).collect();
		self.total = b - a;
		let (n, name) = (b - a, name.clone());
		self.found = Some(lang_text(move || trf!("Файл {name}: {} — выделена строка из «Проверок»", "File {name}: {} — the line from “Checks” is highlighted", plural(n, tr("строка", "line"), tr("строки", "lines"), tr("строк", "lines")))));
		self.chip = None;
		self.searched = true;
		self.inline = None;
		self.query = String::new();
		self.file_sel = file_sel;
		self.reset_layouts();
		self.selected = Some(idx - a);
		self.scroll_to = Some(idx - a);
		self.page = 0;
		self.auto_anchor = None;
	}

	fn checks_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect) {
		let p = self.pal;
		if self.data.is_none() {
			let msg = if self.loading.is_some() { tr("Загрузка…", "Loading…") } else { tr("Укажите папки и нажмите «Загрузить» — проверки запустятся сами", "Set the folders and click “Load” — the checks will start by themselves") };
			ui.painter().rect(rect, 12, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
			ui.painter().text(rect.center(), Align2::CENTER_CENTER, msg, f_body(14.0), p.muted);
			return;
		}
		if self.report.is_none() {
			self.run_checks();
		}
		let rows = self.visible_rows();
		let checked = self.report.as_ref().map(|r| r.checked).unwrap_or(0);
		let counts: Vec<usize> = (0..checks::CATS.len()).map(|c| rows.iter().filter(|x| x.cat == c).count()).collect();
		let sev_col = |s: u8| match s { 0 => p.warn, 1 => p.caution, _ => p.accent };
		let sev_txt = |c: usize| match checks::CATS[c].2 {
			0 => tr("ошибка — может сломать текст или игру", "error — may break the text or the game"),
			1 => tr("пропуск — одинаковые тексты одной строкой", "skip — identical texts in one line"),
			_ => tr("проверить — бывает и верно", "check — may be correct"),
		};

		let lw = 340.0;
		let left = Rect::from_min_max(rect.min, Pos2::new(rect.min.x + lw, rect.max.y));
		let mut y = left.min.y;
		let flash = self.flash.as_ref().filter(|(_, t)| t.elapsed().as_secs_f32() < 1.5).map(|(m, _)| m.clone());
		if let Some(m) = flash {
			ui.painter().text(Pos2::new(left.min.x, y + 14.0), Align2::LEFT_CENTER, m, f_body(12.0), p.ok_strong);
			ctx.request_repaint_after(std::time::Duration::from_millis(150));
		} else {
			ui.painter().galley(Pos2::new(left.min.x, y + 8.0), ui.fonts(|f| f.layout_job(caps_job(&trf!("Проверено: {}", "Checked: {}", plural(checked, tr("реплика", "line"), tr("реплики", "lines"), tr("реплик", "lines"))), p.muted))), p.muted);
		}
		{
			let br = Rect::from_min_size(Pos2::new(left.max.x - 150.0, y), Vec2::new(150.0, 30.0));
			let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(br));
			if primary_button_icon(&mut bu, &p, tr("Проверить заново", "Check again"), Some("refresh"), br.size(), 8, f_semi(13.0), true).clicked() {
				self.ignored = read_set(&ign_file(), false);
				self.run_checks();
				self.flash(tr("Проверено заново", "Checked again"));
				return;
			}
		}
		y += 40.0;
		for (c, (_, _, sev)) in checks::CATS.iter().enumerate() {
			let title = &cat_title(c);
			let r =Rect::from_min_size(Pos2::new(left.min.x, y), Vec2::new(lw, 50.0));
			let resp = ui.interact(r, ui.id().with(("cat", c)), Sense::click());
			let on = self.cat == c;
			ui.painter().rect(r, 10, if on { p.sel } else if resp.hovered() { p.div2 } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, if on { p.accent } else { p.div }), StrokeKind::Inside);
			let col = sev_col(*sev);
			ui.painter().circle_filled(Pos2::new(r.min.x + 17.0, r.center().y), 5.0, col);
			ui.painter().text(Pos2::new(r.min.x + 32.0, r.min.y + 16.0), Align2::LEFT_CENTER, *title, f_semi(14.0), p.text);
			ui.painter().text(Pos2::new(r.min.x + 32.0, r.min.y + 35.0), Align2::LEFT_CENTER, sev_txt(c), f_body(12.0), p.muted);
			ui.painter().text(Pos2::new(r.max.x - 14.0, r.center().y), Align2::RIGHT_CENTER, group(counts[c]), f_semi(18.0), if counts[c] == 0 { p.ok_strong } else { col });
			if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
				self.cat = c;
				self.auto_anchor = None;
			}
			y += 50.0 + 6.0;
		}
		{
			let r = Rect::from_min_size(Pos2::new(left.min.x, y + 4.0), Vec2::new(lw, 40.0));
			let resp = ui.interact(r, ui.id().with("hidden_btn"), Sense::click());
			let st = Stroke::new(1.0_f32, if resp.hovered() { p.accent } else { p.div });
			ui.painter().extend(egui::Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], st, 6.0, 4.0));
			ui.painter().text(Pos2::new(r.min.x + 14.0, r.center().y), Align2::LEFT_CENTER, tr("Скрытые — «Не ошибка»", "Hidden — “Not an error”"), f_body(13.5), p.text);
			ui.painter().text(Pos2::new(r.max.x - 14.0, r.center().y), Align2::RIGHT_CENTER, group(self.ignored.len()), f_body(13.5), p.muted);
			if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
				self.hidden_open = true;
			}
			y += 56.0;
		}
		{
			let br = Rect::from_min_size(Pos2::new(left.min.x, y), Vec2::new(lw, 30.0));
			let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(br));
			if small_button(&mut bu, &p, tr("Выгрузить в Excel", "Export to Excel"), Some("sheet"), 30.0, !rows.is_empty(), p.text).on_hover_text(tr("Находки всех разделов (без скрытых) — в файл .xlsx, по листу на раздел", "Findings of all sections (without hidden ones) — to an .xlsx file, one sheet per section")).clicked() {
				self.export_checks(&rows);
			}
			y += 40.0;
		}
		{
			let mut job = egui::text::LayoutJob::single_section(
				tr("Нажмите колёсико мыши в списке и ведите мышь вверх или вниз — список поедет сам. Ещё нажатие — стоп.", "Press the mouse wheel in the list and move the mouse up or down — the list scrolls by itself. Press again to stop.").to_string(),
				egui::TextFormat { font_id: f_body(12.0), color: p.muted, line_height: Some(18.0), ..Default::default() },
			);
			job.wrap.max_width = lw;
			let g = ui.fonts(|f| f.layout_job(job));
			ui.painter().galley(Pos2::new(left.min.x, y), g, p.muted);
		}

		let right = Rect::from_min_max(Pos2::new(rect.min.x + lw + 18.0, rect.min.y), rect.max);
		ui.painter().rect(right, 12, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
		let title = cat_title(self.cat);
		let desc = cat_desc_ui(self.cat);
		let hx = right.min.x + 18.0;
		ui.painter().text(Pos2::new(hx, right.min.y + 22.0), Align2::LEFT_CENTER, format!("{title} · {}", group(counts[self.cat])), f_semi(16.0), p.text);
		{
			let r = Rect::from_min_size(Pos2::new(hx, right.min.y + 36.0), Vec2::new(right.width() - 36.0, 18.0));
			paint_text_clipped(ui, r, desc, f_body(12.5), p.muted, Align2::LEFT_CENTER);
			ui.interact(r, ui.id().with("cat_desc"), Sense::hover()).on_hover_text(desc);
		}
		{
			let cy = right.min.y + 62.0;
			ui.painter().text(Pos2::new(hx, cy + 15.0), Align2::LEFT_CENTER, tr("Показывать:", "Show:"), f_body(13.0), p.muted);
			let mut cx = hx + ui.fonts(|f| f.layout_no_wrap(tr("Показывать:", "Show:").into(), f_body(13.0), p.muted).size().x) + 10.0;
			for k in 0..kinds().len() {
				let label = kind_label(k);
				let n = rows.iter().filter(|x| x.cat == self.cat && x.kind == k).count();
				let text = format!("{label}  {}", group(n));
				let tw = ui.fonts(|f| f.layout_no_wrap(text.clone(), f_body(13.0), p.text).size().x) + 46.0;
				let r = Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(tw, 30.0));
				let resp = ui.interact(r, ui.id().with(("kind", k)), Sense::click());
				let on = self.kinds[k];
				ui.painter().rect(r, 15, if on { p.sel } else if resp.hovered() { p.div2 } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, if on { p.accent } else { p.div }), StrokeKind::Inside);
				let b = Rect::from_center_size(Pos2::new(r.min.x + 19.0, r.center().y), Vec2::splat(14.0));
				tick_mark(ui.painter(), b, if on { 2 } else { 0 });
				ui.painter().text(Pos2::new(r.min.x + 34.0, r.center().y), Align2::LEFT_CENTER, text, f_body(13.0), if on { p.text } else { p.muted });
				if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
					self.kinds[k] = !self.kinds[k];
				}
				cx += tw + 8.0;
			}
		}
		let body = Rect::from_min_max(Pos2::new(right.min.x + 1.0, right.min.y + 104.0), Pos2::new(right.max.x - 1.0, right.max.y - 1.0));
		ui.painter().line_segment([Pos2::new(right.min.x + 1.0, body.min.y - 1.0), Pos2::new(right.max.x - 1.0, body.min.y - 1.0)], Stroke::new(1.0_f32, p.div));
		let list_rect = Rect::from_min_max(Pos2::new(body.min.x + 10.0, body.min.y + 4.0), Pos2::new(body.max.x - BAR_W - 2.0, body.max.y - 4.0));
		let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
		child.set_clip_rect(list_rect.expand2(Vec2::new(0.0, 4.0)));
		let mut act_open: Option<usize> = None;
		let mut act_menu: Option<(usize, Pos2)> = None;
		let mut act_hide: Vec<String> = Vec::new();

		let auto_v = self.auto_scroll(ctx, body);


		let items: Vec<&Row> = rows.iter().filter(|x| x.cat == self.cat && self.kinds[x.kind]).collect();
		enum Ent<'a> {
			Group(&'a str, Vec<&'a Row>),
			One(&'a Row, bool),
		}
		let mut ents: Vec<Ent> = Vec::new();
		if self.cat == checks::CAT_UNTR {
			ents.extend(items.iter().map(|r| Ent::One(r, false)));
		} else {
			let mut order: Vec<&str> = Vec::new();
			let mut by: HashMap<&str, Vec<&Row>> = HashMap::new();
			for r in &items {
				if !by.contains_key(r.what.as_str()) {
					order.push(r.what.as_str());
				}
				by.entry(r.what.as_str()).or_default().push(r);
			}
			order.sort_by_key(|w| std::cmp::Reverse(by[w].len()));
			for w in order {
				let v = by.remove(w).unwrap_or_default();
				if v.len() == 1 {
					ents.push(Ent::One(v[0], false));
					continue;
				}
				let open = self.open_group.as_ref().is_some_and(|(c, g)| *c == self.cat && g == w);
				ents.push(Ent::Group(w, v.clone()));
				if open {
					ents.extend(v.into_iter().map(|r| Ent::One(r, true)));
				}
			}
		}
		let mut act_group: Option<String> = None;
		let row_h = if self.cat == checks::CAT_UNTR { 64.0 } else { 86.0 };
		let mut sa = egui::ScrollArea::vertical().id_salt(("items", self.cat)).auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
		if let Some(o) = self.bar_set.remove("items") {
			sa = sa.vertical_scroll_offset(o);
		}
		let out = sa.show_rows(&mut child, row_h, ents.len(), |ui, range| {
			for i in range {
				let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
				let (it, rr) = match &ents[i] {
					Ent::Group(w, v) => {
						let open = self.open_group.as_ref().is_some_and(|(c, g)| *c == self.cat && g == w);
						if resp.hovered() || open {
							ui.painter().rect_filled(rr, 6, p.div2.gamma_multiply(if open { 0.9 } else { 0.5 }));
						}
						let tw = rr.width() - 166.0;
						let tx = rr.min.x + 8.0;
						let g = ui.painter().layout_no_wrap(w.to_string(), f_mono(12.0), p.warn);
						let wr = Rect::from_min_size(Pos2::new(tx, rr.min.y + 8.0), Vec2::new((g.size().x + 14.0).min(tw - 140.0), 20.0));
						ui.painter().rect_filled(wr, 4, p.warn.gamma_multiply(0.16));
						paint_text_clipped(ui, wr.shrink2(Vec2::new(7.0, 0.0)), w, f_mono(12.0), p.warn, Align2::LEFT_CENTER);
						ui.painter().text(Pos2::new(wr.max.x + 10.0, wr.center().y), Align2::LEFT_CENTER, plural(v.len(), tr("реплика", "line"), tr("реплики", "lines"), tr("реплик", "lines")), f_semi(14.0), p.warn);
						let mut files: Vec<&str> = Vec::new();
						for r in v {
							if !files.contains(&r.file.as_str()) {
								files.push(r.file.as_str());
							}
						}
						let more = if files.len() > 4 { trf!(" и ещё {} файлов", " and {} more files", files.len() - 4) } else { String::new() };
						let wh = format!("{}{more}", files.iter().take(4).copied().collect::<Vec<_>>().join(", "));
						paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx, rr.min.y + 32.0), Vec2::new(tw, 18.0)), &wh, f_body(12.0), p.muted, Align2::LEFT_CENTER);
						paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx, rr.min.y + 54.0), Vec2::new(tw, 18.0)), &trf!("например: {}", "e.g.: {}", v[0].ru.trim()), f_body(12.5), p.text, Align2::LEFT_CENTER);
						let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(Pos2::new(rr.max.x - 140.0, rr.min.y + 6.0), Pos2::new(rr.max.x - 4.0, rr.max.y - 6.0))).layout(egui::Layout::top_down(egui::Align::Max)));
						bu.spacing_mut().item_spacing.y = 6.0;
						if small_button(&mut bu, &p, if open { tr("Свернуть", "Collapse") } else { tr("Показать все", "Show all") }, Some(if open { "chevron-up" } else { "chevron-down" }), 28.0, true, p.accent).clicked() || resp.clicked() {
							act_group = Some(w.to_string());
						}
						if small_button(&mut bu, &p, tr("Не ошибка · все", "Not an error · all"), Some("eye-off"), 26.0, true, p.muted).on_hover_text(tr("Убрать из списка все реплики группы (вернуть — «Скрытые»)", "Remove all lines of the group from the list (to bring them back — “Hidden”)")).clicked() {
							act_hide.extend(v.iter().map(|r| r.key.clone()));
						}
						ui.painter().line_segment([Pos2::new(rr.min.x, rr.max.y), Pos2::new(rr.max.x, rr.max.y)], Stroke::new(1.0_f32, p.div2));
						continue;
					}
					Ent::One(r, true) => {
						ui.painter().rect_filled(Rect::from_min_size(Pos2::new(rr.min.x + 8.0, rr.min.y + 4.0), Vec2::new(3.0, rr.height() - 8.0)), 1, p.warn.gamma_multiply(0.6));
						(*r, rr.with_min_x(rr.min.x + 24.0))
					}
					Ent::One(r, false) => (*r, rr),
				};
				if resp.hovered() {
					ui.painter().rect_filled(rr, 6, p.div2.gamma_multiply(0.5));
				}
				let tw = rr.width() - 166.0;
				if it.cat == checks::CAT_UNTR {
					let tx = rr.min.x + 8.0;
					let cnt = format!(" ({})", group(it.count));
					let cw = ui.fonts(|f| f.layout_no_wrap(cnt.clone(), f_semi(14.0), p.text).size().x);
					let t = if it.en.is_empty() { it.ru.clone() } else { it.en.clone() };
					let tg = ui.fonts(|f| f.layout_no_wrap(t.clone(), f_mono(13.5), p.text).size().x).min(tw - cw - 20.0);
					paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx, rr.min.y + 10.0), Vec2::new(tg, 20.0)), &t, f_mono(13.5), p.text, Align2::LEFT_CENTER);
					ui.painter().text(Pos2::new(tx + tg, rr.min.y + 20.0), Align2::LEFT_CENTER, cnt, f_semi(14.0), p.caution);
					let wh = if it.count == 1 { trf!("{} · строка {}", "{} · line {}", it.file, it.line) } else { it.files.clone() };
					paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx, rr.min.y + 34.0), Vec2::new(tw - 8.0, 18.0)), &wh, f_body(12.0), p.muted, Align2::LEFT_CENTER);
				} else {
					let fx = rr.min.x + 8.0;
					if it.pair == checks::NO_PAIR && it.line == 0 {
						ui.painter().text(Pos2::new(fx, rr.min.y + 16.0), Align2::LEFT_CENTER, tr("файл", "file"), f_mono(12.5), p.text);
					} else {
						paint_text_clipped(ui, Rect::from_min_size(Pos2::new(fx, rr.min.y + 7.0), Vec2::new(116.0, 18.0)), &it.file, f_mono(12.5), p.text, Align2::LEFT_CENTER);
						ui.painter().text(Pos2::new(fx, rr.min.y + 34.0), Align2::LEFT_CENTER, trf!("строка {}", "line {}", it.line), f_body(11.5), p.muted);
					}
					let tx = rr.min.x + 130.0;
					let tw2 = tw - 130.0;
					let mut ty = rr.min.y + 8.0;
					let nl = it.what.starts_with('\\') || it.pair == checks::NO_PAIR;
					let chip_col = if nl { p.caution } else { p.warn };
					let g = ui.painter().layout_no_wrap(it.what.clone(), f_mono(12.0), chip_col);
					let wr = Rect::from_min_size(Pos2::new(tx, ty), Vec2::new((g.size().x + 14.0).min(tw2), 20.0));
					ui.painter().rect_filled(wr, 4, chip_col.gamma_multiply(0.16));
					paint_text_clipped(ui, wr.shrink2(Vec2::new(7.0, 0.0)), &it.what, f_mono(12.0), chip_col, Align2::LEFT_CENTER);
					ty += 24.0;
					if !it.en.is_empty() {
						ui.painter().text(Pos2::new(tx, ty + 9.0), Align2::LEFT_CENTER, "EN", f_semi(11.5), p.muted);
						paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx + 28.0, ty), Vec2::new(tw2 - 28.0, 18.0)), &it.en, f_body(12.5), p.muted, Align2::LEFT_CENTER);
						ty += 22.0;
						ui.painter().text(Pos2::new(tx, ty + 9.0), Align2::LEFT_CENTER, "RU", f_semi(11.5), p.accent);
						paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx + 28.0, ty), Vec2::new(tw2 - 28.0, 18.0)), &it.ru, f_body(12.5), p.text, Align2::LEFT_CENTER);
					} else {
						paint_text_clipped(ui, Rect::from_min_size(Pos2::new(tx, ty), Vec2::new(tw2, 36.0)), &it.ru, f_body(12.5), p.text, Align2::LEFT_CENTER);
					}
				}
				let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(Pos2::new(rr.max.x - 140.0, rr.min.y + 6.0), Pos2::new(rr.max.x - 4.0, rr.max.y - 6.0))).layout(egui::Layout::top_down(egui::Align::Max)));
				bu.spacing_mut().item_spacing.y = 6.0;
				if it.pair != checks::NO_PAIR && (small_button(&mut bu, &p, tr("Открыть в сверке", "Open in Compare"), Some("external"), 28.0, true, p.accent).clicked() || resp.double_clicked()) {
					act_open = Some(it.pair);
				}
				if it.pair != checks::NO_PAIR && resp.secondary_clicked() {
					act_menu = resp.interact_pointer_pos().map(|pp| (it.pair, pp));
				}
				if small_button(&mut bu, &p, tr("Не ошибка", "Not an error"), Some("eye-off"), 26.0, true, p.muted).on_hover_text(tr("Убрать из списка (вернуть — «Скрытые»)", "Remove from the list (to bring it back — “Hidden”)")).clicked() {
					act_hide.push(it.key.clone());
				}
				ui.painter().line_segment([Pos2::new(rr.min.x, rr.max.y), Pos2::new(rr.max.x, rr.max.y)], Stroke::new(1.0_f32, p.div2));
			}
		});
		if auto_v != 0.0 {
			let max_off = (out.content_size.y - out.inner_rect.height()).max(0.0);
			self.bar_set.insert("items", (out.state.offset.y + auto_v).clamp(0.0, max_off));
		}
		self.checks_off = out.state.offset.y;
		if let Some(o) = vbar(ui, &p, "items", Rect::from_min_max(Pos2::new(body.max.x - BAR_W, body.min.y + 6.0), Pos2::new(body.max.x - 5.0, body.max.y - 6.0)), out.state.offset.y, out.content_size.y, out.inner_rect.height()) {
			self.bar_set.insert("items", o);
			self.auto_anchor = None;
			ctx.request_repaint();
		}
		if items.is_empty() {
			ui.painter().text(body.center(), Align2::CENTER_CENTER, tr("Ничего не найдено", "Nothing found"), f_body(14.0), p.ok_strong);
		}
		self.auto_cursor(ctx, auto_v);
		let all_rows = if self.hidden_open { self.all_rows() } else { std::rc::Rc::new(Vec::new()) };
		if act_menu.is_some() {
			self.check_menu = act_menu;
		}
		if let Some(i) = act_open {
			self.open_pair(i);
			ctx.request_repaint();
		}
		if let Some(w) = act_group {
			let same = self.open_group.as_ref().is_some_and(|(c, g)| *c == self.cat && *g == w);
			self.open_group = if same { None } else { Some((self.cat, w)) };
		}
		if !act_hide.is_empty() {
			self.ignored.extend(act_hide);
			self.rows_cache = None;
			if let Err(e) = write_set(&ign_file(), tr("скрытые кнопкой «Не ошибка» (раздел, файл, строка)", "hidden with the “Not an error” button (section, file, line)"), &self.ignored) {
				self.flash(&trf!("✖ Список «Не ошибка» не записан — после перезапуска строки вернутся. {e}", "✖ The “Not an error” list was not saved — after a restart the lines will come back. {e}"));
			}
		}
		if self.hidden_open {
			self.hidden_window(ctx, &all_rows);
		}
	}

	/// The "Icons in the text" window: the unpacked game folder, the device, assignment of the 900+ codes.
	///
	/// Окно «Значки в русском тексте»: папка разобранной игры, устройство, назначение кодов 900+.
	fn buttons_window(&mut self, ctx: &egui::Context) {
		use crate::liberl_buttons::{self as kb, pad_table};
		let devs = kb::devices();
		#[allow(non_snake_case)]
		let DEVICES = devs;
		let p = self.pal;
		self.btn.ensure_loaded();
		if self.btn_codes.is_none()
			&& let Some(d) = self.data.as_ref() {
				self.btn_codes = Some(kb::scan(d.pairs.iter().filter_map(|x| x.ru.as_ref().map(|s| s.text.clone()))));
			}
		let codes: Vec<(u32, usize, String)> = self.btn_codes.as_ref().map(|m| m.iter().map(|(k, v)| (*k, v.0, v.1.clone())).collect()).unwrap_or_default();
		let actions: Vec<&(u32, usize, String)> = codes.iter().filter(|x| !kb::is_atlas(x.0)).collect();
		let n_atlas = codes.iter().filter(|x| kb::is_atlas(x.0)).count();
		if self.btn_sel.is_none() {
			self.btn_sel = actions.first().map(|x| x.0);
		}
		let mut close = false;
		let mut changed = false;
		let screen = ctx.screen_rect();
		egui::Area::new(egui::Id::new("btn_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
			let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
			ui.painter().rect_filled(r, 0, Color32::from_black_alpha(if p.dark { 120 } else { 70 }));
		});
		let w = 1000f32.min(screen.width() - 40.0);
		let h = 760f32.min(screen.height() - 30.0);
		let rect = Rect::from_center_size(screen.center(), Vec2::new(w, h));
		egui::Area::new(egui::Id::new("btn_box")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
			let _ = ui.allocate_exact_size(rect.size(), Sense::hover());
			let painter = ui.painter().clone();
			painter.add(egui::epaint::Shadow { offset: [0, 14], blur: 40, spread: 0, color: Color32::from_black_alpha(70) }.as_shape(rect, 14));
			painter.rect(rect, 14, p.bg, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
			let x0 = rect.min.x + 22.0;
			let iw = rect.width() - 44.0;
			painter.text(Pos2::new(x0, rect.min.y + 26.0), Align2::LEFT_CENTER, tr("Значки в тексте", "Icons in the text"), f_semi(18.0), p.text);
			painter.text(Pos2::new(x0, rect.min.y + 50.0), Align2::LEFT_CENTER, tr("Коды <I…> показываются картинками из текстур игры — только здесь, в Сверке (английский и русский столбцы). В файлы перевода ничего не пишется.", "<I…> codes are shown as pictures from the game textures — only here, in Compare (the English and Russian columns). Nothing is written to the translation files."), f_body(12.5), p.muted);
			let mut y = rect.min.y + 70.0;
			{
				let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, 30.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
				let mut on = self.btn.on;
				if checkbox(&mut r, &p, &mut on, tr("Показывать значки в тексте", "Show icons in the text"), 16.0, f_body(13.5)).changed() {
					self.btn.on = on;
					changed = true;
				}
				r.add_space(24.0);
				let mut faces = self.show_faces;
				if checkbox(&mut r, &p, &mut faces, tr("Показывать портреты в тексте", "Show portraits in the text"), 16.0, f_body(13.5)).on_hover_text(tr("Портрет говорящего в столбце «Файл»", "Speaker portrait in the “File” column")).changed() {
					self.show_faces = faces;
					changed = true;
				}
			}
			y += 38.0;
			{
				painter.galley(Pos2::new(x0, y), ui.fonts(|f| f.layout_job(caps_job(tr("Значки и кнопки какой игры показывать", "Which game's icons and buttons to show"), p.muted))), p.muted);
				y += 20.0;
				let gap = 12.0;
				let games: &[(&str, &str)] = crate::liberl_buttons::games();
				let cw = (iw - gap * (games.len() as f32 - 1.0)) / games.len() as f32;
				let ch = 54.0;
				for (gi, (name, key)) in games.iter().enumerate() {
					let r = Rect::from_min_size(Pos2::new(x0 + gi as f32 * (cw + gap), y), Vec2::new(cw, ch));
					let resp = ui.interact(r, egui::Id::new(("btn_game", gi)), Sense::click());
					let sel = self.btn.game_dir.trim() == *key;
					let fill = if sel { p.sel } else if resp.hovered() { p.div2 } else { p.bg };
					painter.rect(r, 10, fill, Stroke::new(if sel { 2.0 } else { 1.0_f32 }, if sel { p.accent_strong } else { p.div }), StrokeKind::Inside);
					let c = Pos2::new(r.min.x + 22.0, r.min.y + 19.0);
					if sel {
						painter.circle_filled(c, 7.0, p.accent_strong);
						painter.circle_filled(c, 3.0, p.bg);
					} else {
						painter.circle_stroke(c, 6.5, Stroke::new(1.5_f32, p.muted));
					}
					painter.text(Pos2::new(r.min.x + 38.0, r.min.y + 19.0), Align2::LEFT_CENTER, *name, f_semi(15.0), p.text);
					painter.text(Pos2::new(r.min.x + 38.0, r.min.y + 39.0), Align2::LEFT_CENTER, trf!("значки и кнопки из {name}", "icons and buttons from {name}"), f_body(12.0), p.muted);
					if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !sel {
						self.btn.game_dir = key.to_string();
						changed = true;
					}
				}
				y += ch + 8.0;
			}
			let st_col = if self.btn.ready() { p.muted } else { p.warn };
			paint_text_clipped(ui, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, 18.0)), &self.btn.status, f_body(12.0), st_col, Align2::LEFT_CENTER);
			y += 26.0;
			{
				let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, 32.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
				r.label(egui::RichText::new(tr("Устройство", "Device")).font(f_body(13.0)).color(p.muted));
				r.add_space(10.0);
				let mut dev = self.btn.device;
				let tips = [tr("кнопки DualSense (как на экране настроек игры)", "DualSense buttons (as on the game settings screen)"), "", "", "", tr("цветные кнопки DualShock 4", "colored DualShock 4 buttons"), tr("клавиши и мышь назначаются отдельно от геймпада", "keys and mouse are assigned separately from the gamepad")];
				if segmented(&mut r, &p, "btn_dev", &DEVICES, &mut dev, None, 30.0, 7, f_body(13.0), &tips) {
					self.btn.device = dev;
					self.btn.changed();
					changed = true;
				}
			}
			y += 42.0;
			painter.text(Pos2::new(x0, y + 8.0), Align2::LEFT_CENTER, trf!("Значков icons.png в тексте: {} — показываются сами. Ниже коды действий 900+: часть кнопок взята из экрана настроек и справки игры, остальные назначьте.", "icons.png icons in the text: {} — shown automatically. Below are action codes 900+: some buttons are taken from the game settings and help screens, assign the rest.", n_atlas), f_body(12.5), p.text);
			y += 24.0;
			let pal_h = 150.0;
			let list_rect = Rect::from_min_max(Pos2::new(rect.min.x + 12.0, y), Pos2::new(rect.max.x - 12.0, rect.max.y - 62.0 - pal_h));
			painter.line_segment([Pos2::new(rect.min.x + 1.0, y), Pos2::new(rect.max.x - 1.0, y)], Stroke::new(1.0_f32, p.div));
			let mut c = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
			c.set_clip_rect(list_rect);
			let row_h = 40.0;
			let mut pick: Option<u32> = None;
			egui::ScrollArea::vertical().id_salt("btn_list").auto_shrink([false, false]).show_rows(&mut c, row_h, actions.len(), |ui, range| {
				for i in range {
					let (n, cnt, ex) = actions[i];
					let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
					if self.btn_sel == Some(*n) {
						ui.painter().rect_filled(rr, 6, p.sel);
					} else if resp.hovered() {
						ui.painter().rect_filled(rr, 6, p.div2);
					}
					ui.painter().text(Pos2::new(rr.min.x + 10.0, rr.center().y), Align2::LEFT_CENTER, kb::code_label(*n), f_mono(13.0), p.text);
					ui.painter().text(Pos2::new(rr.min.x + 90.0, rr.center().y), Align2::LEFT_CENTER, trf!("{cnt} раз", "{cnt} times"), f_body(12.0), p.muted);
					let hint = kb::action_name(*n).unwrap_or("");
					paint_text_clipped(ui, Rect::from_min_size(Pos2::new(rr.min.x + 160.0, rr.min.y + 2.0), Vec2::new(rr.width() - 360.0, 16.0)), hint, f_semi(12.0), p.accent_strong, Align2::LEFT_CENTER);
					paint_text_clipped(ui, Rect::from_min_size(Pos2::new(rr.min.x + 160.0, rr.min.y + 19.0), Vec2::new(rr.width() - 360.0, 18.0)), ex, f_body(12.0), p.text, Align2::LEFT_CENTER);
					let ar = Rect::from_min_max(Pos2::new(rr.max.x - 190.0, rr.min.y + 5.0), Pos2::new(rr.max.x - 8.0, rr.max.y - 5.0));
					match (self.btn.label(*n), self.btn.icon(ctx, *n)) {
						(Some(l), Some((tex, asp))) => {
							let ih = 26.0;
							ui.painter().image(tex.id(), Rect::from_min_size(Pos2::new(ar.max.x - 110.0 - ih * asp, ar.center().y - ih / 2.0), Vec2::new(ih * asp, ih)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
							ui.painter().text(Pos2::new(ar.max.x - 100.0, ar.center().y - 7.0), Align2::LEFT_CENTER, l, f_body(12.5), p.text);
							ui.painter().text(Pos2::new(ar.max.x - 100.0, ar.center().y + 8.0), Align2::LEFT_CENTER, if self.btn.is_custom(*n) { tr("назначено вами", "assigned by you") } else { tr("из файлов игры", "from the game files") }, f_body(10.5), p.muted);
						}
						(Some(l), None) => {
							ui.painter().text(Pos2::new(ar.max.x - 100.0, ar.center().y), Align2::LEFT_CENTER, l, f_body(12.5), p.text);
						}
						_ => {
							ui.painter().rect(Rect::from_min_size(Pos2::new(ar.max.x - 110.0, ar.min.y + 2.0), Vec2::new(106.0, ar.height() - 4.0)), 6, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
							ui.painter().text(Pos2::new(ar.max.x - 57.0, ar.center().y), Align2::CENTER_CENTER, tr("не назначено", "not assigned"), f_body(12.0), p.muted);
						}
					}
					if resp.clicked() {
						pick = Some(*n);
					}
				}
			}).middle_scroll(&c);
			if let Some(n) = pick {
				self.btn_sel = Some(n);
			}
			if actions.is_empty() {
				painter.text(list_rect.center(), Align2::CENTER_CENTER, if self.data.is_some() { tr("В русском тексте нет кодов 900+", "The Russian text has no 900+ codes") } else { tr("Загрузите файлы — тогда здесь появятся коды из текста", "Load the files — then the codes from the text will appear here") }, f_body(13.0), p.muted);
			}
			let py = rect.max.y - 58.0 - pal_h;
			painter.line_segment([Pos2::new(rect.min.x + 1.0, py), Pos2::new(rect.max.x - 1.0, py)], Stroke::new(1.0_f32, p.div));
			let sel = self.btn_sel;
			let title = match sel {
				Some(n) => trf!("Кнопка для {} — {}", "Button for {} — {}", kb::code_label(n), DEVICES[self.btn.device]),
				None => tr("Выберите код в списке", "Choose a code in the list").into(),
			};
			painter.galley(Pos2::new(x0, py + 8.0), ui.fonts(|f| f.layout_job(caps_job(&title, p.muted))), p.muted);
			if self.btn.device < 5 {
				painter.text(Pos2::new(rect.max.x - 22.0, py + 14.0), Align2::RIGHT_CENTER, tr("Ctrl+клик — комбинация (L2+R2) · кнопка по месту — на других геймпадах своя", "Ctrl+click — combination (L2+R2) · position-based button — other gamepads have their own"), f_body(11.5), p.muted);
			} else {
				painter.text(Pos2::new(rect.max.x - 22.0, py + 14.0), Align2::RIGHT_CENTER, tr("Ctrl+клик — комбинация клавиш", "Ctrl+click — key combination"), f_body(11.5), p.muted);
			}
			let items: Vec<(String, String)> = if self.btn.device < 5 { pad_table().iter().map(|x| (format!("p:{}:{}", self.btn.device, x.0), x.0.to_string())).collect() } else { kb::keys().into_iter().map(|k| (format!("k:{}", k.0), k.0)).collect() };
			let pr = Rect::from_min_max(Pos2::new(x0 - 6.0, py + 26.0), Pos2::new(rect.max.x - 16.0, py + pal_h));
			let mut pc = ui.new_child(egui::UiBuilder::new().max_rect(pr));
			pc.set_clip_rect(pr);
			let cw = if self.btn.device < 5 { 60.0 } else { 46.0 };
			let mut chosen: Option<String> = None;
			egui::ScrollArea::vertical().id_salt("btn_pal").auto_shrink([false, false]).show(&mut pc, |ui| {
				ui.horizontal_wrapped(|ui| {
					ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
					for (key, val) in &items {
						let (r, resp) = ui.allocate_exact_size(Vec2::new(cw, if self.btn.device < 5 { 56.0 } else { 46.0 }), Sense::click());
						let cur = sel.and_then(|n| if self.btn.device < 5 { self.btn.pad_of(n) } else { self.btn.kb_of(n) }).map(|c| kb::split_combo(&c).contains(val)).unwrap_or(false);
						if cur {
							ui.painter().rect(r, 7, p.sel, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
						} else if resp.hovered() {
							ui.painter().rect_filled(r, 7, p.div2);
						}
						if let Some((tex, asp)) = self.btn.cell(ctx, key) {
							let ih = if self.btn.device < 5 { 30.0f32 } else { 32.0 };
							let iw2 = (ih * asp).min(cw - 6.0);
							let ih2 = iw2 / asp;
							ui.painter().image(tex.id(), Rect::from_center_size(Pos2::new(r.center().x, r.min.y + 4.0 + ih / 2.0), Vec2::new(iw2, ih2)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
						} else {
							ui.painter().text(Pos2::new(r.center().x, r.min.y + 18.0), Align2::CENTER_CENTER, val, f_body(12.0), p.text);
						}
						if self.btn.device < 5 {
							let lab = pad_table().iter().find(|x| x.0 == val).map(|x| trc(x.1)).unwrap_or("");
							paint_text_clipped(ui, Rect::from_min_size(Pos2::new(r.min.x, r.max.y - 16.0), Vec2::new(cw, 14.0)), lab, f_body(10.5), p.muted, Align2::CENTER_CENTER);
						}
						let resp = resp.on_hover_text(val.as_str());
						if let (true, Some(n)) = (resp.clicked(), sel) {
							let add = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
							let now = if self.btn.device < 5 { self.btn.pad_of(n) } else { self.btn.kb_of(n) };
							chosen = Some(match (add, now) {
								(true, Some(c)) => {
									let mut parts = kb::split_combo(&c);
									if let Some(i) = parts.iter().position(|x| x == val) {
										if parts.len() > 1 {
											parts.remove(i);
										}
									} else {
										parts.push(val.clone());
									}
									parts.join("+")
								}
								_ => val.clone(),
							});
						}
					}
				});
			}).middle_scroll(&pc);
			if let (Some(v), Some(n)) = (chosen, sel) {
				if self.btn.device < 5 {
					self.btn.pad.insert(n, v);
				} else {
					self.btn.kb.insert(n, v);
				}
				self.btn.save_map();
				self.btn.changed();
				changed = true;
			}
			let fr = Rect::from_min_max(Pos2::new(rect.min.x + 22.0, rect.max.y - 50.0), Pos2::new(rect.max.x - 22.0, rect.max.y - 12.0));
			let mut fu = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(egui::Layout::right_to_left(egui::Align::Center)));
			fu.spacing_mut().item_spacing.x = 8.0;
			if primary_button_icon(&mut fu, &p, tr("Готово", "Done"), Some("check"), Vec2::new(110.0, 34.0), 8, f_semi(14.0), true).clicked() {
				close = true;
			}
			let can_clear = sel.map(|n| if self.btn.device < 5 { self.btn.pad.contains_key(&n) } else { self.btn.kb.contains_key(&n) }).unwrap_or(false);
			if small_button(&mut fu, &p, tr("Убрать своё назначение", "Remove your assignment"), Some("eraser"), 34.0, can_clear, p.text).clicked()
				&& let Some(n) = sel {
					if self.btn.device < 5 {
						self.btn.pad.remove(&n);
					} else {
						self.btn.kb.remove(&n);
					}
					self.btn.save_map();
					self.btn.changed();
					changed = true;
				}
			let mut lu = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(egui::Layout::left_to_right(egui::Align::Center)));
			lu.label(egui::RichText::new(trf!("Назначения хранятся в {} рядом с программой.", "Assignments are stored in {} next to the program.", kb::map_file())).font(f_body(11.5)).color(p.muted));
		});
		if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
			close = true;
		}
		if changed {
			self.btn.ensure_loaded();
			self.save_settings();
			self.reset_layouts();
		}
		if close {
			self.btn_open = false;
		}
	}

	/// The Hidden window: everything removed with "Not an error", with its section and a Restore button.
	///
	/// Окно «Скрытые»: всё, что убрано кнопкой «Не ошибка», с разделом и кнопкой «Вернуть».
	fn hidden_window(&mut self, ctx: &egui::Context, all: &[Row]) {
		let p = self.pal;
		let mut list: Vec<(String, String, String, String)> = Vec::new();
		let mut seen = HashSet::new();
		for r in all {
			if self.ignored.contains(&r.key) && seen.insert(r.key.clone()) {
				let sec = cat_title(r.cat).to_string();
				let wh = if r.pair == checks::NO_PAIR { tr("файл", "file").to_string() } else if r.cat == checks::CAT_UNTR && r.count > 1 { format!("{} ({})", r.files, group(r.count)) } else { trf!("{} · строка {}", "{} · line {}", r.file, r.line) };
				let t = if r.cat == checks::CAT_UNTR { r.en.clone() } else { r.ru.clone() };
				list.push((r.key.clone(), sec, wh, t));
			}
		}
		for k in &self.ignored {
			if !seen.contains(k) {
				let mut it = k.split('\t');
				let sec = sec_ui(it.next().unwrap_or(""));
				let f = it.next().unwrap_or("").to_string();
				let rest = it.next().unwrap_or("").to_string();
				list.push((k.clone(), sec, if f.is_empty() { "—".into() } else { f }, trf!("{rest} (сейчас не найдено)", "{rest} (not found now)")));
			}
		}
		list.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
		let mut back: Vec<String> = Vec::new();
		let mut close = false;
		let mut bar_new = self.bar_set.remove("hidden");
		let mut bar_out: Option<f32> = None;
		let screen = ctx.screen_rect();
		egui::Area::new(egui::Id::new("hid_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
			let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
			ui.painter().rect_filled(r, 0, Color32::from_black_alpha(if p.dark { 120 } else { 70 }));
		});
		let w = 900f32.min(screen.width() - 40.0);
		let h = 620f32.min(screen.height() - 40.0);
		let rect = Rect::from_center_size(screen.center(), Vec2::new(w, h));
		egui::Area::new(egui::Id::new("hid_box")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
			let _ = ui.allocate_exact_size(rect.size(), Sense::hover());
			let painter = ui.painter().clone();
			painter.add(egui::epaint::Shadow { offset: [0, 14], blur: 40, spread: 0, color: Color32::from_black_alpha(70) }.as_shape(rect, 14));
			painter.rect(rect, 14, p.bg, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
			painter.text(Pos2::new(rect.min.x + 22.0, rect.min.y + 26.0), Align2::LEFT_CENTER, trf!("Скрытые — отмечены «Не ошибка» · {}", "Hidden — marked “Not an error” · {}", group(list.len())), f_semi(18.0), p.text);
			painter.text(Pos2::new(rect.min.x + 22.0, rect.min.y + 50.0), Align2::LEFT_CENTER, tr("«Вернуть» — строка снова появится в своём разделе.", "“Restore” — the line will appear in its section again."), f_body(13.0), p.muted);
			let body = Rect::from_min_max(Pos2::new(rect.min.x + 12.0, rect.min.y + 70.0), Pos2::new(rect.max.x - 8.0, rect.max.y - 62.0));
			painter.line_segment([Pos2::new(rect.min.x + 1.0, body.min.y), Pos2::new(rect.max.x - 1.0, body.min.y)], Stroke::new(1.0_f32, p.div));
			let lr = Rect::from_min_max(body.min, Pos2::new(body.max.x - BAR_W, body.max.y));
			let mut c = ui.new_child(egui::UiBuilder::new().max_rect(lr));
			c.set_clip_rect(lr);
			let row_h = 48.0;
			let mut sa = egui::ScrollArea::vertical().id_salt("hidden_list").auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
			if let Some(o) = bar_new.take() {
				sa = sa.vertical_scroll_offset(o);
			}
			let out = sa.show_rows(&mut c, row_h, list.len(), |ui, range| {
				for i in range {
					let (key, sec, wh, t) = &list[i];
					let (rr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());
					let sg = ui.painter().layout_no_wrap(sec.clone(), f_body(12.0), p.text);
					let sr = Rect::from_min_size(Pos2::new(rr.min.x + 6.0, rr.center().y - 11.0), Vec2::new(sg.size().x + 14.0, 22.0));
					ui.painter().rect_filled(sr, 4, p.sel);
					ui.painter().galley(Pos2::new(sr.min.x + 7.0, sr.center().y - sg.size().y / 2.0), sg, p.text);
					paint_text_clipped(ui, Rect::from_min_size(Pos2::new(rr.min.x + 150.0, rr.min.y + 6.0), Vec2::new(rr.width() - 270.0, 18.0)), wh, f_mono(12.0), p.muted, Align2::LEFT_CENTER);
					paint_text_clipped(ui, Rect::from_min_size(Pos2::new(rr.min.x + 150.0, rr.min.y + 25.0), Vec2::new(rr.width() - 270.0, 18.0)), t, f_body(12.5), p.text, Align2::LEFT_CENTER);
					let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(Pos2::new(rr.max.x - 110.0, rr.min.y + 8.0), Pos2::new(rr.max.x - 4.0, rr.max.y - 8.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
					if small_button(&mut bu, &p, tr("Вернуть", "Restore"), Some("rotate-ccw"), 30.0, true, p.accent).clicked() {
						back.push(key.clone());
					}
					ui.painter().line_segment([Pos2::new(rr.min.x, rr.max.y), Pos2::new(rr.max.x, rr.max.y)], Stroke::new(1.0_f32, p.div2));
				}
			}).middle_scroll(&c);
			if let Some(o) = vbar(ui, &p, "hidden", Rect::from_min_max(Pos2::new(body.max.x - BAR_W + 2.0, body.min.y + 4.0), Pos2::new(body.max.x - 3.0, body.max.y - 4.0)), out.state.offset.y, out.content_size.y, out.inner_rect.height()) {
				bar_out = Some(o);
			}
			if list.is_empty() {
				painter.text(body.center(), Align2::CENTER_CENTER, tr("Скрытых строк нет", "No hidden lines"), f_body(14.0), p.muted);
			}
			let fr = Rect::from_min_max(Pos2::new(rect.min.x + 22.0, rect.max.y - 54.0), Pos2::new(rect.max.x - 22.0, rect.max.y - 12.0));
			let mut fu = ui.new_child(egui::UiBuilder::new().max_rect(fr).layout(egui::Layout::right_to_left(egui::Align::Center)));
			fu.spacing_mut().item_spacing.x = 8.0;
			if primary_button_icon(&mut fu, &p, tr("Закрыть", "Close"), Some("x"), Vec2::new(110.0, 34.0), 8, f_semi(14.0), true).clicked() {
				close = true;
			}
			if small_button(&mut fu, &p, tr("Вернуть все", "Restore all"), Some("rotate-ccw"), 34.0, !list.is_empty(), p.text).clicked() {
				back = list.iter().map(|x| x.0.clone()).collect();
			}
		});
		if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
			close = true;
		}
		if !back.is_empty() {
			for k in back {
				self.ignored.remove(&k);
			}
			self.rows_cache = None;
			if let Err(e) = write_set(&ign_file(), tr("скрытые кнопкой «Не ошибка» (раздел, файл, строка)", "hidden with the “Not an error” button (section, file, line)"), &self.ignored) {
				self.flash(&trf!("✖ Список «Не ошибка» не записан — после перезапуска строки вернутся. {e}", "✖ The “Not an error” list was not saved — after a restart the lines will come back. {e}"));
			}
		}
		if let Some(o) = bar_out {
			self.bar_set.insert("hidden", o);
			ctx.request_repaint();
		}
		if close {
			self.hidden_open = false;
		}
	}
}

const BAR_W: f32 = 14.0;

/// Scroll bar: an outlined track and a thumb in the button color (at least 64 pixels long).
/// Returns the new offset if the thumb was dragged or the track was clicked.
///
/// Полоса прокрутки: дорожка с контуром и ползунок цвета кнопок (не короче 64 точек).
/// Возвращает новое смещение, если ползунок потащили или щёлкнули по дорожке.
fn vbar(ui: &egui::Ui, p: &Pal, id: &'static str, track: Rect, offset: f32, content: f32, view: f32) -> Option<f32> {
	let track = Rect::from_min_max(Pos2::new(track.max.x - 10.0, track.min.y), track.max);
	if content <= view + 1.0 || track.height() < 20.0 {
		return None;
	}
	let max_off = content - view;
	let hh = (view / content * track.height()).max(64.0).min(track.height());
	let free = (track.height() - hh).max(1.0);
	let t = (offset / max_off).clamp(0.0, 1.0);
	let handle = Rect::from_min_size(Pos2::new(track.min.x, track.min.y + t * free), Vec2::new(track.width(), hh));
	let resp = ui.interact(track, ui.id().with(("vbar", id)), Sense::click_and_drag());
	let grab_id = ui.id().with(("vbar_grab", id));
	let mut new = None;
	if resp.drag_started() || resp.clicked() {
		if let Some(pp) = resp.interact_pointer_pos() {
			let grab = if handle.contains(pp) { pp.y - handle.min.y } else { hh / 2.0 };
			ui.ctx().data_mut(|d| d.insert_temp(grab_id, grab));
			let y = (pp.y - grab - track.min.y).clamp(0.0, free);
			new = Some(y / free * max_off);
		}
	} else if resp.dragged()
		&& let Some(pp) = resp.interact_pointer_pos() {
			let grab: f32 = ui.ctx().data(|d| d.get_temp(grab_id)).unwrap_or(hh / 2.0);
			let y = (pp.y - grab - track.min.y).clamp(0.0, free);
			new = Some(y / free * max_off);
		}
	let hot = resp.hovered() || resp.dragged();
	let painter = ui.painter();
	painter.rect(track, 6, scroll_track(p), Stroke::NONE, StrokeKind::Inside);
	let fill = if resp.dragged() { p.accent_strong } else if hot { p.accent_strong.gamma_multiply(0.9) } else { p.accent };
	painter.rect(handle.shrink(1.0), 5, fill, Stroke::new(1.0_f32, p.accent_strong), StrokeKind::Inside);
	if hot {
		ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
	}
	new
}

fn code_names(d: &compare::Data) -> std::collections::HashMap<(u8, u32), usize> {
	use std::collections::HashMap;
	let mut by_ord: HashMap<(u8, u32), usize> = HashMap::new();
	let mut tbl: [Option<PathBuf>; 2] = [None, None];
	for (i, pr) in d.pairs.iter().enumerate() {
		let f = pr.file.rsplit('/').next().unwrap_or("");
		let (kind, pre, name) = if f.starts_with("t_item.") { (0u8, "ItemTableData#", "t_item.tbl") } else if f.starts_with("t_skill.") { (1, "SkillParam#", "t_skill.tbl") } else { continue };
		if let Some(o) = pr.id.strip_prefix(pre).and_then(|r| r.strip_suffix(".name")).and_then(|k| k.parse::<u32>().ok()) {
			by_ord.insert((kind, o), i);
		}
		if tbl[kind as usize].is_none()
			&& let Some(s) = pr.en.as_ref() {
				let orig = liberl_tool::liberl::jobs::orig_of_file(&s.path).into_iter().flat_map(|o| ["table_en", "table"].map(|r| o.join(r).join(name)));
				tbl[kind as usize] = orig.chain(s.path.ancestors().skip(1).take(5).flat_map(|a| ["_original/table_en", "_original/table", "table_en", ""].map(|r| a.join(r).join(name)))).find(|p| p.is_file());
			}
	}
	let mut out = HashMap::new();
	for (kind, (path, sec)) in tbl.iter().zip(["ItemTableData", "SkillParam"]).enumerate() {
		let Some(b) = path.as_ref().and_then(|p| std::fs::read(p).ok()) else { continue };
		for (id, k) in tbl_ids(&b, sec) {
			if let Some(&i) = by_ord.get(&(kind as u8, k)) {
				out.insert((kind as u8, id), i);
			}
		}
	}
	out
}

/// Section of a #TBL table: record ID (u16 at the start) -> record number.
///
/// Раздел таблицы #TBL: ID записи (u16 в начале) -> номер записи.
fn tbl_ids(d: &[u8], section: &str) -> Vec<(u32, u32)> {
	let mut m = Vec::new();
	let u32at = |o: usize| d.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
	if d.get(0..4) != Some(b"#TBL") {
		return m;
	}
	for i in 0..u32at(4).unwrap_or(0) {
		let h = 8 + i * 80;
		let Some(name) = d.get(h..h + 64) else { break };
		if name.split(|&c| c == 0).next() != Some(section.as_bytes()) {
			continue;
		}
		let (Some(off), Some(sz), Some(cnt)) = (u32at(h + 68), u32at(h + 72), u32at(h + 76)) else { break };
		for k in 0..cnt {
			let Some(x) = d.get(off + k * sz..off + k * sz + 2) else { break };
			m.push((u16::from_le_bytes([x[0], x[1]]) as u32, k as u32));
		}
	}
	m
}


fn codes_into(job: &mut egui::text::LayoutJob, raw: &str, hits: &[String], dict_terms: &[String], z: f32, p: &Pal) {
	let (text, codes) = compare::clean_codes(raw, true);
	let chars: Vec<char> = text.chars().collect();
	let mut mark = vec![0u8; chars.len()];
	for (m, terms) in [(1u8, hits), (2u8, dict_terms)] {
		for (a, b) in compare::highlights(&text, terms) {
			for x in &mut mark[a.min(chars.len())..b.min(chars.len())] {
				*x = m;
			}
		}
	}
	let fmt = |bg: Color32| egui::TextFormat { font_id: f_body(14.0 * z), color: p.text, background: bg, line_height: Some(20.3 * z), ..Default::default() };
	let cfmt = egui::TextFormat { font_id: f_mono(11.5 * z), color: p.muted, line_height: Some(20.3 * z), ..Default::default() };
	let (mut ci, mut k) = (0usize, 0usize);
	loop {
		while ci < codes.len() && codes[ci].0 <= k {
			job.append(&codes[ci].1, 0.0, cfmt.clone());
			ci += 1;
		}
		if k >= chars.len() {
			break;
		}
		let next = codes.get(ci).map_or(chars.len(), |c| c.0);
		let mut e = k + 1;
		while e < chars.len() && e < next && mark[e] == mark[k] {
			e += 1;
		}
		let bg = match mark[k] {
			1 => p.hit,
			2 => p.dict,
			_ => Color32::TRANSPARENT,
		};
		job.append(&chars[k..e].iter().collect::<String>(), 0.0, fmt(bg));
		k = e;
	}
	if raw.trim().is_empty() {
		job.append(" ", 0.0, fmt(Color32::TRANSPARENT));
	}
}
