//! LiberlTool window (egui): decompiling and building Trails in the Sky 1st / 2nd Chapter.
//!
//! Окно LiberlTool (egui) — декомпиляция и сборка Trails in the Sky 1st / 2nd Chapter.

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
use crate::liberl_pick::{Event as PEvent, Item as PItem, Mode as PMode, Picker};
use liberl_tool::liberl::jobs;
use liberl_tool::liberl::game::Game;
use liberl_tool::liberl::jobs::{self as kjobs, Options};

/// Program name: the settings and log files, message titles.
///
/// Имя программы: файлы настроек и журнала, заголовки сообщений.
fn prog() -> &'static str {
	"LiberlTool"
}

fn title() -> &'static str {
	concat!("LiberlTool ", env!("VER_LIBERLTOOL"), env!("VER_SUFFIX"), " — Trails in the Sky 1st Chapter / 2nd Chapter")
}

fn game_items() -> [&'static str; 3] {
	[tr("Определить по папке игры", "Detect from the game folder"), "Trails in the Sky 1st Chapter", "Trails in the Sky 2nd Chapter"]
}

const TTF_KIND: TtfKind = TtfKind { atlas: true, sjis: false, font_exts: &["fnt", "json"] };

fn ttf_job(j: TtfJob) -> Result<String, String> {
	let (out, png, n) = liberl_tool::liberl::fnt::ttf_files(&j.font, &j.atlas, &j.ttf, &j.chars)?;
	Ok(trf!("Букв из .ttf: {} → {} (+ .fnt), атлас {}", "Letters from the .ttf: {} → {} (+ .fnt), atlas {}", n, out.display(), png.display()))
}

#[derive(Default)]
struct Shared {
	log: Mutex<Vec<String>>,
	done: AtomicUsize,
	total: AtomicUsize,
	finished: AtomicBool,
	cancel: AtomicBool,
	/// pause: the job waits before the next file (Stop releases it too)
	///
	/// пауза: работа ждёт перед следующим файлом («Стоп» снимает и её)
	pause: AtomicBool,
	/// file being processed
	///
	/// файл, который сейчас в работе
	current: Mutex<String>,
	/// the build was stopped by the translation check: what is broken (scene, line, what is wrong)
	///
	/// сборка остановлена проверкой перевода: что сломано (сцена, реплика, что не так)
	check: Mutex<Vec<String>>,
}

struct GuiSink {
	shared: Arc<Shared>,
	ctx: egui::Context,
}

impl jobs::Sink for GuiSink {
	fn log(&self, s: &str) {
		self.shared.log.lock().unwrap().push(s.to_string());
		self.ctx.request_repaint();
	}
	fn progress(&self, done: usize, total: usize) {
		self.shared.done.store(done, Ordering::SeqCst);
		self.shared.total.store(total, Ordering::SeqCst);
		self.ctx.request_repaint();
	}
	fn cancelled(&self) -> bool {
		while self.shared.pause.load(Ordering::SeqCst) && !self.shared.cancel.load(Ordering::SeqCst) {
			std::thread::sleep(std::time::Duration::from_millis(100));
		}
		self.shared.cancel.load(Ordering::SeqCst)
	}
	fn current(&self, name: &str) {
		*self.shared.current.lock().unwrap() = name.to_string();
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
	Decompile,
	Compile,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
	Start,
	Normal,
	Done,
	Warn,
}

struct LogLine {
	time: String,
	text: String,
	kind: Kind,
}

#[derive(Clone)]
enum Action {
	Start(Op),
	ForceBuild,
}

fn sel_game(sel: usize) -> Option<Game> {
	match sel {
		1 => Some(Game::Sky1),
		2 => Some(Game::Sky2),
		_ => None,
	}
}


fn now() -> String {
	let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64 + local_offset();
	let s = t.rem_euclid(86400);
	format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// Offset of the local time from UTC, in seconds.
///
/// Смещение местного времени от UTC в секундах.
fn local_offset() -> i64 {
	#[cfg(windows)]
	{
		#[repr(C)]
		struct SystemTime {
			y: u16, m: u16, dow: u16, d: u16, h: u16, mi: u16, s: u16, ms: u16,
		}
		#[repr(C)]
		struct Tzi {
			bias: i32,
			sname: [u16; 32],
			sdate: SystemTime,
			sbias: i32,
			dname: [u16; 32],
			ddate: SystemTime,
			dbias: i32,
		}
		unsafe extern "system" {
			fn GetTimeZoneInformation(tz: *mut Tzi) -> u32;
		}
		unsafe {
			let mut tz: Tzi = std::mem::zeroed();
			let r = GetTimeZoneInformation(&mut tz);
			let extra = if r == 2 { tz.dbias } else { tz.sbias };
			-((tz.bias + extra) as i64) * 60
		}
	}
	#[cfg(not(windows))]
	{
		0
	}
}

struct App {
	pal: Pal,
	settings: Settings,
	src: String,
	proj: String,
	out: String,
	/// file name mask: "c0100, t_item, c01*" (empty: all)
	///
	/// маска имён файлов: «c0100, t_item, c01*» (пусто — все)
	mask: String,
	/// the mask is on (the checkbox in the File mask field); off means all files, the mask text is kept
	///
	/// маска включена (галка в поле «Маска файлов»): снята — все файлы, текст маски сохраняется
	mask_on: bool,
	game_sel: usize,
	tab: usize,
	/// window tab: 0 decompile, 1 build
	///
	/// вкладка окна: 0 — разборка, 1 — сборка
	page: usize,
	ttf: TtfPage,
	log: Vec<LogLine>,
	log_to_end: bool,
	shared: Option<Arc<Shared>>,
	op: Option<Op>,
	op_start: Instant,
	last_done: Option<Op>,
	status: String,
	flash: Option<(String, Instant)>,
	dialog: Dialog<Action>,
	first_frame: bool,
	/// the open "What to decompile" / "What to build" window
	///
	/// открытое окно «Что разбирать» / «Что собрать»
	pick: Option<Picker>,
	/// selection for decompiling: (game folder, ticked items)
	///
	/// выбор для разборки: (папка игры, пункты с галочками)
	dec_sel: Option<(String, Vec<PItem>)>,
	/// build: roughly how much will be written (from "What to build"), to measure the build speed
	///
	/// сборка: сколько примерно запишется (из окна «Что собрать») — для замера скорости сборки
	build_est: u64,
	/// selection for the next build (None: everything)
	///
	/// выбор для ближайшей сборки (None — всё)
	build_once: Option<Vec<String>>,
	/// decompile: whether to put files without text (models, map scenes, sounds) into the project (the File format step)
	///
	/// разборка: класть ли файлы без перевода (модели, сцены карт, звуки) — шаг «Формат файлов»
	other_files: bool,
	/// decompile: a file that can't be decompiled goes into the folder as it is (otherwise it is skipped)
	///
	/// разборка: файл не разобрался — в папку как есть (иначе пропустить)
	keep_failed: bool,
	tex_dds: bool,
	/// decompile: tables to .json (otherwise .xlsx), kept in the .ini (table_fmt)
	///
	/// разборка: таблицы в .json (иначе .xlsx), хранится в .ini (table_fmt)
	tables_json: bool,
	/// the folder structure step of "What to decompile" (None: not chosen): applied to the project folder when the
	/// decompile starts, not when it is chosen, otherwise changing the project folder or the game afterwards would lose it
	///
	/// шаг «Папки проекта» в «Что разбирать» (None — не выбирали): применяется к папке проекта при запуске
	/// разборки, а не при выборе — иначе смена папки проекта или игры после выбора его теряет
	sections: Option<bool>,
	/// the next build runs without the translation check ("Build anyway")
	///
	/// следующая сборка — без проверки перевода («Собрать всё равно»)
	skip_check: bool,
	/// folders of the last build, for "Build anyway"
	///
	/// выбор папок последней сборки — для «Собрать всё равно»
	last_build: Option<Vec<String>>,
	/// the "What to build" window is already done for the next build
	///
	/// окно «Что собрать» уже пройдено для ближайшей сборки
	build_ready: bool,
	/// game detected from the source for the label: (source field, game), so the disk isn't checked every frame
	///
	/// игра по «Откуда» для подписи: (поле «Откуда», игра) — чтобы не проверять диск каждый кадр
	det_cache: std::cell::RefCell<Option<(String, Option<Game>)>>,
}

impl App {
	fn new(cc: &eframe::CreationContext) -> App {
		setup_fonts(&cc.egui_ctx);
		set_dialog_owner(cc);
		egui_extras::install_image_loaders(&cc.egui_ctx);
		let st = Settings::load(&format!("{}.ini", prog()), prog());
		load_ui_lang(st.get("lang"));
		let dark = st.get("dark") == Some("1");
		let pal = Pal::get(dark);
		apply_visuals(&cc.egui_ctx, &pal);
		let game_sel = st.get("title").and_then(|v| v.parse::<usize>().ok()).filter(|&v| v < 3).unwrap_or(0);
		let g = sel_game(game_sel);
		let key_p = g.map(|g| format!("proj_{}", g.key())).unwrap_or_else(|| "proj".into());
		let key_o = g.map(|g| format!("out_{}", g.key())).unwrap_or_else(|| "out".into());
		let proj = st.get(&key_p).or(st.get("proj")).map(|s| s.to_string()).unwrap_or_default();
		let out = st.get(&key_o).or(st.get("out")).map(|s| s.to_string()).unwrap_or_default();
		crate::liberl_pick::set_speed(st.get("unpack_speed").and_then(|v| v.parse().ok()).unwrap_or(0.0));
		crate::liberl_pick::set_build_speed(st.get("build_speed").and_then(|v| v.parse().ok()).unwrap_or(0.0));
		
		App {
			pal,
			src: st.get_or("game", "").to_string(),
			proj,
			out,
			mask: st.get_or("mask", "").to_string(),
			mask_on: st.get_or("mask_on", "1") != "0",
			game_sel,
			tab: 0,
			page: st.get("page").and_then(|v| v.parse().ok()).filter(|&v: &usize| v <= 2).unwrap_or(0),
			ttf: TtfPage::load(&st),
			log: Vec::new(),
			log_to_end: false,
			shared: None,
			op: None,
			op_start: Instant::now(),
			last_done: None,
			status: tr("Готов к работе", "Ready").into(),
			flash: None,
			dialog: Dialog::None,
			first_frame: true,
			pick: None,
			dec_sel: None,
			build_est: 0,
			build_once: None,
			tex_dds: st.get("tex_fmt") == Some("dds"),
			other_files: st.get("other_files") == Some("1"),
			keep_failed: st.get("keep_failed") != Some("0"),
			tables_json: st.get("table_fmt") == Some("json"),
			sections: None,
			skip_check: false,
			last_build: None,
			build_ready: false,
			det_cache: Default::default(),
			settings: st,
		}
	}

	fn save_settings(&mut self) {
		let st = &mut self.settings;
		st.set("game", &self.src);
		st.set("mask", &self.mask);
		st.set("mask_on", if self.mask_on { "1" } else { "0" });
		st.set("page", &self.page.to_string());
		self.ttf.save(st);
		st.set("tex_fmt", if self.tex_dds { "dds" } else { "png" });
		st.set("other_files", if self.other_files { "1" } else { "0" });
		st.set("keep_failed", if self.keep_failed { "1" } else { "0" });
		st.set("table_fmt", if self.tables_json { "json" } else { "xlsx" });
		st.set("title", &self.game_sel.to_string());
		st.set("dark", if self.pal.dark { "1" } else { "0" });
		st.set("lang", ui_lang());
		match sel_game(self.game_sel) {
			Some(g) => {
				st.set(&format!("proj_{}", g.key()), &self.proj);
				st.set(&format!("out_{}", g.key()), &self.out);
			}
			None => {
				st.set("proj", &self.proj);
				st.set("out", &self.out);
			}
		}
		st.set("unpack_speed", &format!("{:.0}", crate::liberl_pick::speed()));
		st.set("build_speed", &format!("{:.0}", crate::liberl_pick::build_speed()));
		st.save();
	}

	/// The game changed: each game has its own project and output folders.
	///
	/// Сменили игру: у каждой игры свои папки проекта и сборки.
	fn on_game_changed(&mut self, old: usize) {
		let new = self.game_sel;
		{
			let st = &mut self.settings;
			match sel_game(old) {
				Some(g) => {
					st.set(&format!("proj_{}", g.key()), &self.proj);
					st.set(&format!("out_{}", g.key()), &self.out);
				}
				None => {
					st.set("proj", &self.proj);
					st.set("out", &self.out);
				}
			}
		}
		let g = sel_game(new);
		let (kp, ko) = match g {
			Some(g) => (format!("proj_{}", g.key()), format!("out_{}", g.key())),
			None => ("proj".into(), "out".into()),
		};
		let st = &self.settings;
		self.proj = st.get(&kp).map(|s| s.to_string()).unwrap_or_default();
		self.out = st.get(&ko).map(|s| s.to_string()).unwrap_or_default();
		self.save_settings();
	}

	fn sources(&self) -> (PathBuf, Vec<PathBuf>) {
		let items: Vec<PathBuf> = self.src.split(';').map(|x| x.trim().trim_matches('"').to_string()).filter(|x| !x.is_empty()).map(PathBuf::from).collect();
		if items.len() == 1 && !items[0].is_file() {
			return (items[0].clone(), Vec::new());
		}
		let files: Vec<PathBuf> = items.into_iter().filter(|p| !p.is_dir()).collect();
		let mut o = Options { game_dir: PathBuf::new(), sources: files.clone(), proj_dir: PathBuf::new(), out_dir: PathBuf::new(), scena: true, tables: true, textures: true, tex_dds: false, tables_json: false, check: false, other: true, keep_failed: true, mask: String::new(), only_changed: true, overwrite_edited: false, game: None, include: None, build_only: None };
		o.game_dir = kjobs::source_base(&o);
		(o.game_dir, files)
	}

	fn options(&self) -> Options {
		let (game_dir, sources) = self.sources();
		Options {
			game_dir,
			sources,
			proj_dir: PathBuf::from(self.proj.trim()),
			out_dir: PathBuf::from(self.out.trim()),
			scena: true,
			tables: true,
			textures: true,
			tex_dds: self.tex_dds,
			tables_json: self.tables_json,
			check: !self.skip_check,
			other: true,
			keep_failed: self.keep_failed,
			mask: String::new(),
			only_changed: true,
			overwrite_edited: false,
			game: sel_game(self.game_sel),
			include: self.sel_items().and_then(|v| Picker::selected_keys(v)),
			build_only: self.build_once.clone(),
		}
	}

	/// The source as one existing folder (then the selection window is shown).
	///
	/// «Откуда» — одна существующая папка (тогда показываем окно выбора).
	fn src_dir(&self) -> Option<String> {
		let t = self.src.trim().trim_matches('"');
		if t.is_empty() || t.contains(';') {
			return None;
		}
		std::path::Path::new(t).is_dir().then(|| t.to_string())
	}

	/// Ticked items for the current source folder.
	///
	/// Выбор галочками для текущей папки «Откуда».
	fn sel_items(&self) -> Option<&Vec<PItem>> {
		let d = self.src_dir()?;
		match &self.dec_sel {
			Some((dir, items)) if *dir == d => Some(items),
			_ => None,
		}
	}

	fn open_pick(&mut self, then_start: bool, ctx: &egui::Context) {
		let Some(d) = self.src_dir() else { return };
		let mut pk = match self.sel_items() {
			Some(items) => Picker::with_items(PMode::Decompile, &d, items.clone(), then_start),
			None => Picker::open(PMode::Decompile, &d, then_start, ctx),
		};
		pk.tex_dds = self.tex_dds;
		pk.other_files = self.other_files;
		pk.keep_failed = self.keep_failed;
		pk.tables_json = self.tables_json;
		pk.sections = self.sections.unwrap_or_else(|| liberl_tool::liberl::jobs::uses_sections(std::path::Path::new(self.proj.trim())));
		pk.proj = self.proj.clone();
		self.pick = Some(pk);
	}

	/// Game detected from the source (for the label above the field).
	///
	/// Игра по «Откуда» (для подписи справа над полем).
	fn detected(&self) -> Option<Game> {
		if self.src.trim().is_empty() {
			return None;
		}
		if let Some((src, g)) = self.det_cache.borrow().as_ref()
			&& *src == self.src {
				return *g;
			}
		let (dir, files) = self.sources();
		let d = if files.is_empty() { dir } else { files[0].parent().map(|p| p.to_path_buf()).unwrap_or(dir) };
		let g = liberl_tool::liberl::game::detect(&d);
		*self.det_cache.borrow_mut() = Some((self.src.clone(), g));
		g
	}

	fn push_log(&mut self, text: &str, kind: Kind) {
		self.log.push(LogLine { time: now(), text: text.to_string(), kind });
		self.log_to_end = true;
	}

	fn classify(s: &str) -> Kind {
		let t = s.trim_start();
		if t.starts_with(tr("Готово", "Done")) {
			Kind::Done
		} else if t.starts_with('✖') || t.starts_with(tr("Остановлено", "Stopped")) || t.starts_with("⚠") || t.contains(tr("ошибка", "error")) || t.contains(tr("Ошибка", "Error")) {
			Kind::Warn
		} else if t.starts_with(tr("Декомпиляция (", "Decompiling (")) || t.starts_with(tr("Игра:", "Game:")) || t.starts_with(tr("Сборка", "Building")) && !t.starts_with(tr("Сборка завершена", "Build finished")) {
			Kind::Start
		} else {
			Kind::Normal
		}
	}

	fn start(&mut self, op: Op, ctx: &egui::Context, confirmed: bool) {
		if self.shared.is_some() {
			return;
		}
		let compile = op == Op::Compile;
		if !compile && !confirmed && self.src_dir().is_some() && self.sel_items().is_none() {
			self.open_pick(true, ctx);
			return;
		}
		if compile && !confirmed && !self.build_ready {
			let proj = self.proj.trim().to_string();
			if !proj.is_empty() && std::path::Path::new(&proj).is_dir() {
				self.pick = Some(Picker::open(PMode::Build, &proj, true, ctx));
				return;
			}
		}
		let mut o = self.options();
		if !compile {
			o.other = self.other_files;
		}
		if !compile && o.sources.is_empty() && !o.game_dir.is_dir() {
			self.tab = 1;
			self.push_log(tr("Укажите папку игры или файлы.", "Choose the game folder or files."), Kind::Warn);
			return;
		}
		if let Some(f) = o.sources.iter().find(|f| !f.is_file()) {
			self.dialog = Dialog::Info(trf!("Файл не найден:\n{}", "File not found:\n{}", f.display()));
			return;
		}
		let (no_proj, no_out) = (o.proj_dir.as_os_str().is_empty(), compile && o.out_dir.as_os_str().is_empty());
		if no_proj || no_out {
			let what = match (no_proj, no_out) {
				(true, true) => tr("Укажите папку для правки и папку для собранного.", "Set a folder for editing and a folder for the build."),
				(true, false) => tr("Укажите папку для правки (куда разобрать файлы).", "Set a folder for editing (where to unpack the files)."),
				_ => tr("Укажите папку для собранного (куда сложить готовые файлы).", "Set a folder for the build (where to put the finished files)."),
			};
			self.dialog = Dialog::Info(what.into());
			return;
		}
		let all = [Game::Sky1, Game::Sky2];
		let names: Vec<&str> = all.iter().map(|g| g.name()).collect();
		let word_game = |w: &str| Game::from_key(w).and_then(|g| all.iter().position(|&x| x == g));
		let cur = sel_game(self.game_sel).or_else(|| self.detected()).and_then(|g| all.iter().position(|&x| x == g));
		let chk = DirCheck { game_dir: &o.game_dir, proj: &o.proj_dir, out: compile.then_some(o.out_dir.as_path()), games: &names, game: cur.unwrap_or(0), proj_game: None, word_game: &word_game };
		if let Some(m) = dirs_forbidden(&chk) {
			self.dialog = Dialog::Info(m);
			return;
		}
		if !compile && !confirmed {
			let (n, size) = kjobs::plan(&o);
			let gb = size as f64 / 1073741824.0;
			let free = kjobs::free_space(&o.proj_dir).map(|f| f as f64 / 1073741824.0);
			if free.map(|f| f < gb).unwrap_or(false) {
				self.dialog = Dialog::Ask(
					trf!(
						"НЕ ХВАТИТ МЕСТА НА ДИСКЕ.\n\nБудет распаковано {n} файлов — нужно примерно {gb:.1} ГБ, а на диске папки для правки свободно {:.1} ГБ.\n\nВыберите папку для правки на диске, где больше места, или освободите место.\nЕсли вам нужен только перевод, укажите в «Папка игры или файлы» папку с русификатором — это намного меньше.\n\nВсё равно начать?", "NOT ENOUGH DISK SPACE.\n\n{n} files will be unpacked — about {gb:.1} GB is needed, but the drive of the editing folder has only {:.1} GB free.\n\nChoose an editing folder on a drive with more space, or free up space.\nIf you only need the translation, set “Game folder or files” to the translation patch folder — it is much smaller.\n\nStart anyway?",
						free.unwrap_or(0.0)
					),
					Action::Start(op),
				);
				return;
			} else if gb >= 1.0 {
				self.dialog = Dialog::Ask(
					trf!("Будет распаковано {n} файлов, примерно {gb:.1} ГБ{}.\nЭто может занять много времени.\n\nПродолжить?", "{n} files will be unpacked, about {gb:.1} GB{}.\nThis may take a long time.\n\nContinue?", free.map(|f| trf!(" (свободно {f:.1} ГБ)", " ({f:.1} GB free)")).unwrap_or_default()),
					Action::Start(op),
				);
				return;
			}
		}
		if !confirmed && cur.is_some() && let Some(w) = dirs_suspicious(&chk) {
			self.dialog = Dialog::Ask(trf!("{w}\n\nПроверьте папки. Всё равно начать?", "{w}\n\nCheck the folders. Start anyway?"), Action::Start(op));
			return;
		}
		let out_is_game = !o.game_dir.as_os_str().is_empty() && same_dir(&o.out_dir, &o.game_dir);
		if compile && out_is_game {
			self.dialog = Dialog::Info(tr("При пересборке архивов «Куда сохранять собранное» должна быть другой папкой, не папкой игры: архивы собираются из оригиналов игры. Потом скопируйте собранное в игру с заменой (оригиналы сохраните).", "When rebuilding archives, “Where to save the build” must be a different folder, not the game folder: archives are built from the game originals. Then copy the build into the game, replacing the files (keep the originals).").into());
			return;
		}
		if !compile && let Some(on) = self.sections {
			apply_sections(&self.proj, on);
		}
		self.save_settings();
		self.log.clear();
		self.tab = 1;
		self.status = if compile { tr("Сборка…", "Building…").into() } else { tr("Декомпиляция…", "Decompiling…").into() };
		let shared = Arc::new(Shared::default());
		self.shared = Some(shared.clone());
		self.op = Some(op);
		self.op_start = Instant::now();
		self.last_build = o.build_only.clone();
		self.skip_check = false;
		self.build_once = None;
		self.build_ready = false;
		let est: u64 = if compile { self.build_est } else { self.sel_items().map(|v| v.iter().filter(|i| i.on).map(|i| i.unpacked).sum()).unwrap_or(0) };
		let sink = GuiSink { shared, ctx: ctx.clone() };
		std::thread::spawn(move || {
			let start = Instant::now();
			let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if compile { kjobs::compile(&o, &sink) } else { kjobs::decompile(&o, &sink) }));
			if res.is_err() {
				jobs::Sink::log(&sink, tr("✖ Внутренняя ошибка программы.", "✖ Internal program error."));
				let lines = sink.shared.log.lock().unwrap().clone();
				if let Some(p) = liberl_tool::error_log::save(prog(), if compile { tr("сборка", "build") } else { tr("разборка", "decompile") }, tr("внутренняя ошибка", "internal error"), &lines, true) {
					jobs::Sink::log(&sink, &lformat!("Журнал: {}", "Log: {}", p.display()));
				}
			}
			let cancelled = sink.shared.cancel.load(Ordering::SeqCst);
			if cancelled {
				jobs::Sink::log(&sink, tr("Остановлено пользователем.", "Stopped by the user."));
			}
			jobs::Sink::log(&sink, &lformat!("Время: {:.1} с", "Time: {:.1} s", start.elapsed().as_secs_f32()));
			if let (true, false, Ok(s)) = (compile, cancelled, &res) {
				let secs = start.elapsed().as_secs_f64();
				if est > 0 && secs >= 10.0 && s.ok > 0 {
					crate::liberl_pick::set_build_speed(est as f64 / secs);
				}
			}
			if let (false, false, Ok(s)) = (compile, cancelled, &res) {
				let secs = start.elapsed().as_secs_f64();
				if est > 0 && secs >= 30.0 && s.same * 4 <= s.ok {
					crate::liberl_pick::set_speed(est as f64 / secs);
				}
			}
			if !cancelled && start.elapsed().as_secs() >= 10 {
				let what = if compile { tr("сборка", "build") } else { tr("декомпиляция", "decompile") };
				let text = match &res {
					Ok(s) => trf!("Готово: успешно {}, ошибок {}{}", "Done: {} succeeded, {} failed{}", s.ok, s.failed, if s.warnings > 0 { trf!(", предупреждений {}", ", {} warnings", s.warnings) } else { String::new() }),
					Err(_) => tr("Внутренняя ошибка программы — см. журнал", "Internal program error — see the log").into(),
				};
				crate::gui_common::notify_done(&lformat!("{}: {what} завершена", "{}: {what} finished", prog()), &text);
			}
			if let Ok(s) = &res {
				*sink.shared.check.lock().unwrap() = s.check.clone();
			}
			sink.shared.finished.store(true, Ordering::SeqCst);
			sink.ctx.request_repaint();
		});
	}

	fn poll(&mut self) {
		let Some(sh) = self.shared.clone() else { return };
		let lines: Vec<String> = std::mem::take(&mut *sh.log.lock().unwrap());
		for l in lines {
			for part in l.lines() {
				let k = Self::classify(part);
				self.push_log(part, k);
			}
		}
		let (d, t) = (sh.done.load(Ordering::SeqCst), sh.total.load(Ordering::SeqCst));
		if t > 0 && !sh.finished.load(Ordering::SeqCst) {
			let what = if self.op == Some(Op::Compile) { tr("Сборка", "Build") } else { tr("Декомпиляция", "Decompiling") };
			let left = if d >= 3 && d < t { trf!(" · осталось {}", " · {} left", crate::liberl_pick::fmt_time(self.op_start.elapsed().as_secs_f64() / d as f64 * (t - d) as f64)) } else { String::new() };
			let cur = sh.current.lock().unwrap().clone();
			self.status = trf!("{what}: {d} из {t} файлов{left}{}", "{what}: {d} of {t} files{left}{}", if cur.is_empty() { String::new() } else { format!(" · {cur}") });
		}
		if sh.finished.load(Ordering::SeqCst) {
			let cancelled = sh.cancel.load(Ordering::SeqCst);
			let check = std::mem::take(&mut *sh.check.lock().unwrap());
			if !check.is_empty() {
				let mut list: Vec<String> = check.iter().take(12).map(|s| format!("· {s}")).collect();
				if check.len() > 12 {
					list.push(trf!("… и ещё {} (все — в журнале)", "… and {} more (all in the log)", check.len() - 12));
				}
				self.dialog = Dialog::Ask(trf!("В переводе сломаны служебные коды или подстановки — {}. Игра может показать не то или упасть.\n\n{}\n\nИсправьте их (подробно — вкладка «Проверки» Сверки) или соберите всё равно.\n\nСобрать всё равно?", "The translation has broken control codes or substitutions — {}. The game may show the wrong text or crash.\n\n{}\n\nFix them (details — the “Checks” tab of Compare) or build anyway.\n\nBuild anyway?", check.len(), list.join("\n")), Action::ForceBuild);
			}
			let refused = !cancelled && self.log.iter().any(|l| l.text.trim_start().starts_with('✖')) && !self.log.iter().any(|l| matches!(l.kind, Kind::Done));
			self.status = if cancelled {
				tr("Остановлено", "Stopped").into()
			} else if refused {
				tr("Не выполнено — причина в журнале", "Not done — the reason is in the log").into()
			} else if self.op == Some(Op::Compile) {
				tr("Сборка завершена", "Build finished").into()
			} else {
				tr("Декомпиляция завершена — правьте файлы в папке проекта", "Decompiling finished — edit the files in the project folder").into()
			};
			if !cancelled && !refused {
				self.last_done = self.op;
			}
			self.shared = None;
			self.op = None;
			self.save_settings();
		}
	}

	fn progress(&self) -> Option<f32> {
		let sh = self.shared.as_ref()?;
		let (d, t) = (sh.done.load(Ordering::SeqCst), sh.total.load(Ordering::SeqCst));
		Some(if t == 0 { 0.0 } else { d as f32 / t as f32 })
	}

	fn flash(&mut self, s: &str) {
		self.flash = Some((s.to_string(), Instant::now()));
	}

	/// The File mask field, shared by both tabs.
	///
	/// Поле «Маска файлов»: общее для обеих вкладок.
	#[allow(dead_code)]
	fn mask_field(&mut self, ui: &mut egui::Ui, p: &Pal, mr: Rect, busy: bool) {
		let mut r = ui.new_child(egui::UiBuilder::new().max_rect(mr));
		r.painter().rect(mr, 8, p.surface, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
		let mut cr = r.new_child(egui::UiBuilder::new().max_rect(mr.shrink2(Vec2::new(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
		let mut on = self.mask_on;
		if checkbox(&mut cr, p, &mut on, "", 16.0, f_body(13.0)).on_hover_text(if on { tr("Маска включена — снять: все файлы", "Mask is on — untick: all files") } else { tr("Маска выключена — все файлы; поставить: только файлы по маске", "Mask is off — all files; tick: only files matching the mask") }).changed() && !busy {
			self.mask_on = on;
			self.save_settings();
		}
		if !self.mask_on {
			cr.visuals_mut().override_text_color = Some(p.muted);
		}
		let resp = cr
			.add(egui::TextEdit::singleline(&mut self.mask).frame(false).font(f_body(13.0)).desired_width(mr.width() - 52.0).interactive(!busy && self.mask_on).hint_text(tr("все файлы", "all files")).margin(egui::Margin::ZERO))
			.on_hover_text(tr("Только эти файлы, через запятую: c0100, t_item, c01*\nПусто — все файлы", "Only these files, comma-separated: c0100, t_item, c01*\nEmpty — all files"));
		if resp.lost_focus() {
			self.save_settings();
		}
	}

	fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
		let p = self.pal;
		let full = ui.max_rect();
		let x0 = full.min.x + 22.0;
		let x1 = full.max.x - 22.0;
		let w = x1 - x0;
		let busy = self.shared.is_some();
		let mut y = full.min.y + 18.0;

		y -= 8.0;
		if page_tabs(ui, &p, x0, x1, y, &[tr("Разборка", "Decompile"), tr("Сборка", "Build"), tr("Шрифт из .ttf", "Font from .ttf")], &mut self.page) {
			self.save_settings();
		}
		{
			let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, y - 2.0), Vec2::new(w, 30.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
			if theme_button(&mut r, &p, 26.0).clicked() {
				self.pal = Pal::get(!self.pal.dark);
				apply_visuals(ctx, &self.pal);
				self.save_settings();
			}
			if lang_button(&mut r, &p, 26.0) {
				self.save_settings();
			}
		}
		y += 34.0 + 12.0;
		let label_h = 16.0;
		let prog = self.progress();
		let bh = 76.0;
		let caption = |ui: &egui::Ui, x: f32, y: f32, t: &str, c: Color32| {
			ui.painter().galley(Pos2::new(x, y), ui.fonts(|f| f.layout_job(caps_job(t, c))), c);
		};
		let det = self.detected();
		if self.page == 2 {
			let (ny, job, changed) = ttf_page(ui, &p, x0, w, y, &mut self.ttf, &TTF_KIND, busy);
			if changed {
				self.save_settings();
			}
			match job {
				Some(Ok(j)) => {
					self.save_settings();
					self.tab = 1;
					self.status = tr("Шрифт делается…", "Making the font…").into();
					self.push_log(&trf!("Шрифт из .ttf: {} + {}", "Font from .ttf: {} + {}", j.font.display(), j.ttf.display()), Kind::Start);
					self.ttf.spawn(ctx, move || ttf_job(j));
				}
				Some(Err(e)) => {
					self.status = e.clone();
					self.flash(&e);
				}
				None => {}
			}
			y = ny - bh - 14.0;
		} else if self.page == 0 {
			caption(ui, x0, y, tr("Папка игры или файлы", "Game folder or files"), p.muted);
			let (right, rc) = if let Some(g) = sel_game(self.game_sel) {
				(trf!("Выбрано вручную: {}", "Chosen manually: {}", g.name()), p.accent)
			} else if let Some(g) = det {
				(trf!("Определено по папке: {}", "Detected from the folder: {}", g.name()), p.accent)
			} else if !self.src.trim().is_empty() {
				(tr("Игра не определена — будет Trails in the Sky 1st Chapter", "Game not detected — Trails in the Sky 1st Chapter will be used").to_string(), p.muted)
			} else {
				(tr("Игра определится по папке: sora_1st.exe — 1st Chapter, sora_2nd.exe — 2nd Chapter", "The game is detected from the folder: sora_1st.exe — 1st Chapter, sora_2nd.exe — 2nd Chapter").to_string(), p.muted)
			};
			ui.painter().text(Pos2::new(x1, y + 6.0), Align2::RIGHT_CENTER, right, f_body(11.5), rc);
			y += label_h + 5.0;
			let empty = self.src.trim().is_empty();
			let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, 38.0))));
			let (_, browse, _) = path_field(&mut r, &p, "src", &mut self.src, 38.0, tr("Перетащите сюда папку игры — или нажмите «Обзор…»", "Drop the game folder here — or click “Browse…”"), tr("Обзор…", "Browse…"), empty, !busy);
			if browse {
				let (dir, _) = self.sources();
				if let Some(d) = pick_folder(&dir.to_string_lossy()) {
					self.src = d.display().to_string();
					self.save_settings();
					self.dec_sel = None;
					self.open_pick(false, ctx);
				}
			}
			y += 38.0 + 12.0;

			caption(ui, x0, y, tr("Куда сохранять для правки", "Where to save for editing"), p.muted);
			let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, y + label_h + 5.0), Vec2::new(w, 36.0))));
			let (_, clicked, _) = path_field(&mut r, &p, "proj", &mut self.proj, 36.0, "", tr("Обзор…", "Browse…"), false, !busy);
			if clicked
				&& let Some(d) = pick_folder(&self.proj) {
					self.proj = d.display().to_string();
					self.save_settings();
				}
			y += label_h + 5.0 + 36.0 + 12.0;

			let cw = (w - 14.0) / 2.0;
			caption(ui, x0, y, tr("Игра", "Game"), p.muted);
			caption(ui, x0 + cw + 14.0, y, tr("Что разбирать", "What to decompile"), p.muted);
			let fy = y + label_h + 5.0;
			{
				let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, fy), Vec2::new(cw, 36.0))));
				if busy {
					r.disable();
				}
				let items: Vec<String> = game_items().iter().map(|s| s.to_string()).collect();
				let old = self.game_sel;
				if combo(&mut r, &p, "game", &items, &mut self.game_sel, cw, 36.0, 8, f_body(13.5)) && busy {
					self.game_sel = old;
				} else if self.game_sel != old {
					self.on_game_changed(old);
					if let Some(g) = sel_game(self.game_sel) {
						self.flash(&trf!("Папки проекта и сборки — для {}", "Project and build folders — for {}", g.name()));
					}
				}
			}
			{
				let has = self.src_dir().is_some();
				let t = match self.sel_items() {
					Some(v) => trf!("Файлы: {} из {}", "Files: {} of {}", v.iter().filter(|i| i.on).count(), v.len()),
					None => tr("Файлы…", "Files…").to_string(),
				};
				let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0 + cw + 14.0, fy), Vec2::new(cw, 36.0))));
				if small_button(&mut bu, &p, &t, Some("check"), 36.0, has && !busy, p.accent).on_hover_text(tr("Выбрать галочками, что разбирать", "Tick what to decompile")).clicked() {
					self.open_pick(false, ctx);
				}
			}
			y = fy + 36.0 + 18.0;
			let dec_part = self.sel_items().and_then(|v| {
				let n = v.iter().filter(|i| i.on).count();
				(n < v.len()).then_some((n, v.len()))
			});
			let title = if self.op == Some(Op::Decompile) { tr("Декомпиляция…", "Decompiling…") } else if dec_part.is_some() { tr("Декомпилировать выбранное", "Decompile selected") } else { tr("Декомпилировать всё", "Decompile all") };
			let subt = match dec_part {
				Some((n, m)) => trf!("{n} из {m} → папка проекта", "{n} of {m} → project folder"),
				None => tr("папка игры → папка для правки", "game folder → editing folder").to_string(),
			};
			if action_button(ui, &p, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, bh)), "dec", "archive", title, &subt, busy, self.op == Some(Op::Decompile), prog) {
				self.start(Op::Decompile, ctx, false);
			}
		} else {
			caption(ui, x0, y, tr("Папка для сборки", "Build folder"), p.muted);
			let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, y + label_h + 5.0), Vec2::new(w, 36.0))));
			let (_, clicked, _) = path_field(&mut r, &p, "proj", &mut self.proj, 36.0, "", tr("Обзор…", "Browse…"), false, !busy);
			if clicked
				&& let Some(d) = pick_folder(&self.proj) {
					self.proj = d.display().to_string();
					self.save_settings();
				}
			y += label_h + 5.0 + 36.0 + 12.0;

			caption(ui, x0, y, tr("Куда сохранять собранное", "Where to save the build"), p.muted);
			let mut r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, y + label_h + 5.0), Vec2::new(w, 36.0))));
			let (_, clicked, _) = path_field(&mut r, &p, "out", &mut self.out, 36.0, "", tr("Обзор…", "Browse…"), false, !busy);
			if clicked
				&& let Some(d) = pick_folder(&self.out) {
					self.out = d.display().to_string();
					self.save_settings();
				}
			y += label_h + 5.0 + 36.0 + 12.0;

			let c3 = 170.0;
			let _ = c3;
			let c2 = w;
			caption(ui, x0, y, tr("Как собирать", "How to build"), p.muted);
			let fy = y + label_h + 5.0;
			{
				let r = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x0, fy), Vec2::new(c2, 36.0))));
				let rr = Rect::from_min_size(Pos2::new(x0, fy), Vec2::new(c2, 36.0));
				r.painter().rect(rr, 8, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div2), StrokeKind::Inside);
				r.painter().text(Pos2::new(rr.min.x + 14.0, rr.center().y), Align2::LEFT_CENTER, tr("Пересобрать архивы игры (.pac в pac\\steam)", "Rebuild the game archives (.pac in pac\\steam)"), f_body(13.5), p.muted);
			}
			y = fy + 36.0 + 18.0;
			let title = if self.op == Some(Op::Compile) { tr("Сборка…", "Building…") } else { tr("Собрать", "Build") };
			let subt = tr("Проект → изменённые архивы .pac", "Project → changed .pac archives").to_string();
			if action_button(ui, &p, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, bh)), "build", "package", title, &subt, busy, self.op == Some(Op::Compile), prog) {
				self.start(Op::Compile, ctx, false);
			}
		}
		y += bh + 14.0;

		{
			let row = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, 32.0));
			let mut r = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
			r.spacing_mut().item_spacing.x = 10.0;
			if self.page == 2 {
				if small_button(&mut r, &p, tr("Открыть папку шрифта", "Open font folder"), Some("folder"), 32.0, !self.ttf.font.trim().is_empty(), p.text).clicked() {
					open_folder(&self.ttf.out_dir());
					self.flash(tr("Открыта папка шрифта", "Font folder opened"));
				}
			} else if self.page == 1 {
				if small_button(&mut r, &p, tr("Открыть собранное", "Open build"), Some("folder"), 32.0, true, p.text).clicked() {
					open_folder(&self.out);
					self.flash(tr("Открыта папка собранного", "Build folder opened"));
				}
			} else if small_button(&mut r, &p, tr("Открыть проект", "Open project"), Some("folder"), 32.0, true, p.text).clicked() {
				open_folder(&self.proj);
				self.flash(tr("Открыта папка проекта", "Project folder opened"));
			}
			let paused = busy && self.shared.as_ref().is_some_and(|s| s.pause.load(Ordering::SeqCst));
			if small_button(&mut r, &p, tr("Стоп", "Stop"), Some("stop"), 32.0, busy, p.warn).clicked()
				&& let Some(s) = &self.shared {
					s.cancel.store(true, Ordering::SeqCst);
				}
			let tip = if paused { tr("Продолжить с того же места", "Continue from the same place") } else { tr("Приостановить: текущий файл доделается, следующий не начнётся", "Pause: the current file is finished, the next one won't start") };
			if small_button(&mut r, &p, if paused { tr("Продолжить", "Continue") } else { tr("Пауза", "Pause") }, Some(if paused { "play" } else { "pause" }), 32.0, busy, if paused { p.accent_strong } else { p.text }).on_hover_text(tip).clicked()
				&& let Some(s) = &self.shared {
					s.pause.store(!paused, Ordering::SeqCst);
				}
			let left = r.min_rect();
			let bar_w = (left.min.x - 12.0 - x0).max(50.0);
			let pr = prog.unwrap_or(if self.last_done.is_some() && !busy { 1.0 } else { 0.0 });
			let txt = Rect::from_min_size(Pos2::new(x0, y + 2.0), Vec2::new(bar_w, 16.0));
			paint_text_clipped(ui, Rect::from_min_max(txt.min, Pos2::new(txt.max.x - 60.0, txt.max.y)), if paused { tr("Пауза — нажмите «Продолжить»", "Paused — click “Continue”") } else { ready_status(&self.status) }, f_body(12.0), if paused { p.warn } else { p.muted }, Align2::LEFT_CENTER);
			let pct = if busy { format!("{}%", (pr * 100.0).round() as i32) } else if self.last_done.is_some() { tr("готово", "done").into() } else { String::new() };
			ui.painter().text(Pos2::new(x0 + bar_w, txt.center().y), Align2::RIGHT_CENTER, pct, f_body(12.0), p.muted);
			let bar = Rect::from_min_size(Pos2::new(x0, y + 22.0), Vec2::new(bar_w, 6.0));
			ui.painter().rect_filled(bar, 3, p.div2);
			if pr > 0.0 {
				ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar_w * pr.clamp(0.0, 1.0), 6.0)), 3, if paused { p.warn } else { p.accent });
			}
		}
		y += 32.0 + 16.0;

		let bottom_h = 40.0;
		let panel = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, full.max.y - bottom_h));
		ui.painter().rect(panel, 12, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
		let head = Rect::from_min_size(panel.min, Vec2::new(panel.width(), 40.0));
		{
			let mut tx = head.min.x + 8.0;
			for (i, t) in [tr("Справка", "Help"), tr("Журнал", "Log")].iter().enumerate() {
				let tw = ui.fonts(|f| f.layout_no_wrap(t.to_string(), f_body(13.5), p.text).size().x) + 24.0;
				let tr = Rect::from_min_size(Pos2::new(tx, head.center().y - 14.0), Vec2::new(tw, 28.0));
				let resp = ui.interact(tr, ui.id().with(("tab", i)), Sense::click());
				resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, self.tab == i, *t));
				if self.tab == i {
					ui.painter().rect_filled(tr, 7, p.sel);
				} else if resp.hovered() {
					ui.painter().rect_filled(tr, 7, p.div2);
				}
				ui.painter().text(tr.center(), Align2::CENTER_CENTER, *t, f_body(13.5), if self.tab == i { p.text } else { p.muted });
				if resp.clicked() {
					self.tab = i;
				}
				tx += tw + 4.0;
			}
			ui.painter().line_segment([Pos2::new(panel.min.x + 1.0, head.max.y), Pos2::new(panel.max.x - 1.0, head.max.y)], Stroke::new(1.0_f32, p.div));
		}
		let body = Rect::from_min_max(Pos2::new(panel.min.x + 1.0, head.max.y + 1.0), Pos2::new(panel.max.x - 1.0, panel.max.y - 1.0));
		if self.tab == 1 {
			ui.painter().rect_filled(body, egui::CornerRadius { nw: 0, ne: 0, sw: 11, se: 11 }, p.log);
		}
		let mut r = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink2(Vec2::new(0.0, 0.0))));
		r.set_clip_rect(body);
		if self.tab == 0 {
			self.help(&mut r, &p);
		} else {
			self.log_view(&mut r, &p);
		}

		let br = Rect::from_min_max(Pos2::new(x0, full.max.y - bottom_h), Pos2::new(x1, full.max.y));
		let left = match sel_game(self.game_sel).or(det) {
			Some(g) => trf!("Папки проекта и сборки — для {}", "Project and build folders — for {}", g.name()),
			None => tr("Перед сборкой сохраните оригиналы игры копией", "Before building, keep a copy of the game originals").to_string(),
		};
		let lg = ui.painter().layout_no_wrap(left, f_body(12.0), p.muted);
		let lw = lg.size().x;
		ui.painter().galley(Pos2::new(br.min.x, br.center().y - lg.size().y / 2.0), lg, p.muted);
		if let Some((m, t)) = &self.flash {
			if t.elapsed().as_secs_f32() < 1.8 {
				ui.painter().text(Pos2::new(br.min.x + lw + 16.0, br.center().y), Align2::LEFT_CENTER, m, f_body(12.0), p.ok_strong);
				ctx.request_repaint_after(std::time::Duration::from_millis(200));
			} else {
				self.flash = None;
			}
		}

	}

	fn help(&self, ui: &mut egui::Ui, p: &Pal) {
		let r = ui.max_rect();
		let inner = r.shrink2(Vec2::new(20.0, 16.0));
		let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner));
		egui::ScrollArea::vertical().id_salt("help").auto_shrink([false, false]).show(&mut c, |ui| {
			let intro = tr("LiberlTool — декомпиляция и сборка The Legend of Heroes: Trails in the Sky 1st Chapter и 2nd Chapter (ремейки). Игра определяется сама по папке (sora_1st.exe, sora_2nd.exe) или выберите её в списке «Игра» — у каждой игры свои папки проекта.", "LiberlTool — decompiling and building The Legend of Heroes: Trails in the Sky 1st Chapter and 2nd Chapter (remakes). The game is detected from the folder (sora_1st.exe, sora_2nd.exe), or pick it in the “Game” list — each game has its own project folders.");
			ui.label(egui::RichText::new(intro).font(f_body(14.0)).color(p.muted));
			ui.add_space(14.0);
			let cards = [
				(tr("1 · Папка игры или файлы", "1 · Game folder or files"), tr("«Обзор…» → папка игры или русификатора (или перетащите её в окно). Программа просканирует её и откроет окно «Что разбирать»: отметьте галочками нужное. Открыть окно снова — кнопка «Файлы» справа.", "“Browse…” → the game folder or a translation patch folder (or drag it into the window). The program scans it and opens the “What to decompile” window: tick what you need. To open the window again — the “Files” button on the right.")),
				(tr("2 · Декомпилировать", "2 · Decompile"), tr("Разбирается то, что отмечено, — в «Куда сохранять для правки»: диалоги в .json, таблицы в .xlsx, текстуры в .png или .dds (формат — на втором шаге окна «Что разбирать»); с «прочими файлами» — разметка, сцены и эффекты текстом JSON. Уже изменённые вами файлы не перезаписываются.", "What is ticked is decompiled into “Where to save for editing”: dialogue to .json, tables to .xlsx, textures to .png or .dds (the format is chosen on the second step of the “What to decompile” window); with “other files” — layouts, scenes and effects as JSON text. Files you have already changed are not overwritten.")),
				(tr("3 · Собрать", "3 · Build"), tr("Откроется окно «Что собрать» — отметьте папки, видно, где сколько изменено. Собираются только изменённые файлы — в «Куда сохранять собранное». Скопируйте собранное в папку игры с заменой (оригиналы сохраните).", "The “What to build” window opens — tick folders; it shows how much is changed where. Only changed files are built, into “Where to save the build”. Copy the build into the game folder, replacing the files (keep the originals).")),
			];
			let ttf_card = [ttf_help()];
			let cards = match self.page {
				0 => &cards[..2],
				1 => &cards[2..],
				_ => &ttf_card[..],
			};
			let n = cards.len() as f32;
			let cw = (ui.available_width() - (n - 1.0) * 12.0) / n;
			let h = cards
				.iter()
				.map(|(_, t)| {
					let mut job = egui::text::LayoutJob::single_section(t.to_string(), egui::TextFormat { font_id: f_body(13.5), color: p.text, line_height: Some(20.0), ..Default::default() });
					job.wrap.max_width = cw - 28.0;
					ui.fonts(|f| f.layout_job(job)).size().y
				})
				.fold(0.0f32, f32::max)
				+ 24.0 + 30.0;
			let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
			for (i, (t, txt)) in cards.iter().enumerate() {
				let cr = Rect::from_min_size(Pos2::new(row.min.x + i as f32 * (cw + 12.0), row.min.y), Vec2::new(cw, h));
				ui.painter().rect(cr, 10, Color32::TRANSPARENT, Stroke::new(1.0_f32, p.div), StrokeKind::Inside);
				ui.painter().text(Pos2::new(cr.min.x + 14.0, cr.min.y + 20.0), Align2::LEFT_CENTER, *t, f_semi(15.0), p.accent);
				let mut job = egui::text::LayoutJob::single_section(txt.to_string(), egui::TextFormat { font_id: f_body(13.5), color: p.text, line_height: Some(20.0), ..Default::default() });
				job.wrap.max_width = cw - 28.0;
				let g = ui.fonts(|f| f.layout_job(job));
				ui.painter().galley(Pos2::new(cr.min.x + 14.0, cr.min.y + 38.0), g, p.text);
			}
		}).middle_scroll(&c);
	}

	fn log_view(&mut self, ui: &mut egui::Ui, p: &Pal) {
		let r = ui.max_rect();
		let inner = r.shrink2(Vec2::new(16.0, 10.0));
		let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner));
		let row_h = 12.5 * 1.65;
		let n = self.log.len();
		let mut sa = egui::ScrollArea::vertical().id_salt("log").auto_shrink([false, false]).stick_to_bottom(true);
		if self.log_to_end {
			sa = sa.vertical_scroll_offset((n as f32 * row_h - inner.height()).max(0.0));
			self.log_to_end = false;
		}
		c.spacing_mut().item_spacing.y = 0.0;
		sa.show_rows(&mut c, row_h, n, |ui, range| {
			ui.spacing_mut().item_spacing.y = 0.0;
			for i in range {
				let l = &self.log[i];
				let (rr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());
				ui.painter().text(Pos2::new(rr.min.x, rr.center().y), Align2::LEFT_CENTER, &l.time, f_mono(12.5), p.muted);
				let col = match l.kind {
					Kind::Start => p.accent,
					Kind::Done => p.ok_strong,
					Kind::Warn => p.warn,
					Kind::Normal => p.text,
				};
				paint_text_clipped(ui, Rect::from_min_max(Pos2::new(rr.min.x + 72.0, rr.min.y), rr.max), &l.text, f_mono(12.5), col, Align2::LEFT_CENTER);
			}
		}).middle_scroll(&c);
		if n == 0 {
			ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("Журнал пуст — запустите декомпиляцию или сборку", "The log is empty — start decompiling or building"), f_body(13.0), p.muted);
		}
	}
}

impl eframe::App for App {
	fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
		fit_min_size(ctx, [900.0, 640.0]);
		theme_frame(ctx, &mut self.pal);
		self.poll();
		if let Some(r) = self.ttf.poll() {
			match r {
				Ok(m) => {
					self.status = m.clone();
					self.push_log(&m, Kind::Done);
				}
				Err(e) => {
					self.status = tr("Шрифт не сделан — причина в журнале", "Font not made — the reason is in the log").into();
					self.push_log(&format!("✖ {e}"), Kind::Warn);
				}
			}
		}
		if self.first_frame {
			self.first_frame = false;
		}
		let p = self.pal;
		let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
		let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
		if !dropped.is_empty() && self.page == 2 {
			for d in &dropped {
				let v = d.display().to_string();
				match d.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
					Some("ttf" | "otf" | "ttc") => self.ttf.ttf = v,
					Some("png") if TTF_KIND.atlas => self.ttf.atlas = v,
					_ => self.ttf.font = v,
				}
			}
			self.save_settings();
		} else if !dropped.is_empty() && self.shared.is_none() {
			self.src = dropped.iter().map(|x| x.display().to_string()).collect::<Vec<_>>().join("; ");
			self.save_settings();
			self.dec_sel = None;
			self.page = 0;
			self.open_pick(false, ctx);
		}
		egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ctx, |ui| {
			self.ui(ui, ctx);
		});
		if hovering {
			egui::Area::new(egui::Id::new("drop")).order(egui::Order::Foreground).fixed_pos(Pos2::ZERO).show(ctx, |ui| {
				let r = ctx.screen_rect().shrink(8.0);
				ui.painter().rect_filled(r, 12, p.bg.gamma_multiply(0.86));
				dashed_rect(ui, r, p.accent);
				ui.painter().text(r.center() - Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, tr("Отпустите, чтобы указать папку игры", "Release to set the game folder"), f_semi(26.0), p.accent);
				ui.painter().text(r.center() + Vec2::new(0.0, 18.0), Align2::CENTER_CENTER, tr("Папка игры целиком или файлы .pac", "The whole game folder or .pac files"), f_body(14.0), p.muted);
			});
		}
		if let Some(pk) = &mut self.pick {
			let build = pk.mode == PMode::Build;
			if build && pk.empty() {
				self.pick = None;
				self.build_est = 0;
				self.build_ready = true;
				self.start(Op::Compile, ctx, false);
			} else {
				match pk.show(ctx, &p) {
					PEvent::None => {}
					PEvent::Cancel => self.pick = None,
					PEvent::Done => {
						let pk = self.pick.take().unwrap();
						if build {
							self.build_once = Picker::selected_keys(&pk.items);
							self.build_est = pk.out_estimate();
							self.build_ready = true;
							self.start(Op::Compile, ctx, false);
						} else {
							let n = pk.n_on();
							self.tex_dds = pk.tex_dds;
							self.other_files = pk.other_files;
							self.keep_failed = pk.keep_failed;
							self.tables_json = pk.tables_json;
							self.sections = Some(pk.sections);
							self.save_settings();
							self.dec_sel = Some((pk.dir.clone(), pk.items));
							self.flash(&trf!("Выбрано для разборки: {n}", "Selected for decompiling: {n}"));
							if pk.then_start {
								self.start(Op::Decompile, ctx, false);
							}
						}
					}
				}
			}
		}
		match show_dialog(ctx, &p, prog(), &mut self.dialog) {
			Some(Action::Start(op)) => self.start(op, ctx, true),
			Some(Action::ForceBuild) => {
				self.skip_check = true;
				self.build_once = self.last_build.clone();
				self.build_ready = true;
				self.start(Op::Compile, ctx, true);
			}
			None => {}
		}
		if self.shared.is_some() {
			ctx.request_repaint_after(std::time::Duration::from_millis(100));
		}
	}

	fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
		self.save_settings();
		if let Some(s) = &self.shared {
			s.cancel.store(true, Ordering::SeqCst);
			let t = Instant::now();
			while !s.finished.load(Ordering::SeqCst) && t.elapsed().as_secs() < 30 {
				std::thread::sleep(std::time::Duration::from_millis(50));
			}
		}
	}
}

/// The same folder, even if the paths are written differently.
///
/// Одна и та же папка, даже если пути записаны по-разному.
fn same_dir(a: &std::path::Path, b: &std::path::Path) -> bool {
	if a == b {
		return true;
	}
	match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
		(Ok(x), Ok(y)) => x == y,
		_ => {
			let norm = |p: &std::path::Path| std::path::absolute(p).unwrap_or(p.to_path_buf()).to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
			norm(a) == norm(b)
		}
	}
}

/// Dashed frame with rounded corners (approximated along the sides).
///
/// Пунктирная рамка со скруглёнными углами (приближённо — по сторонам).
fn dashed_rect(ui: &egui::Ui, r: Rect, c: Color32) {
	let s = Stroke::new(2.0_f32, c);
	let p = ui.painter();
	let k = 12.0;
	let sides = [
		(Pos2::new(r.min.x + k, r.min.y), Pos2::new(r.max.x - k, r.min.y)),
		(Pos2::new(r.min.x + k, r.max.y), Pos2::new(r.max.x - k, r.max.y)),
		(Pos2::new(r.min.x, r.min.y + k), Pos2::new(r.min.x, r.max.y - k)),
		(Pos2::new(r.max.x, r.min.y + k), Pos2::new(r.max.x, r.max.y - k)),
	];
	for (a, b) in sides {
		p.extend(egui::Shape::dashed_line(&[a, b], s, 8.0, 6.0));
	}
	for (cx, cy, a0) in [(r.min.x + k, r.min.y + k, 180.0f32), (r.max.x - k, r.min.y + k, 270.0), (r.max.x - k, r.max.y - k, 0.0), (r.min.x + k, r.max.y - k, 90.0)] {
		let pts: Vec<Pos2> = (0..=8).map(|i| {
			let a = (a0 + i as f32 * 90.0 / 8.0).to_radians();
			Pos2::new(cx + k * a.cos(), cy + k * a.sin())
		}).collect();
		p.add(egui::Shape::line(pts, s));
	}
}

/// Window icon (the same as the exe's: icons/liberl_tool.ico).
///
/// Значок окна (тот же, что у exe: icons/liberl_tool.ico).
fn window_icon_liberl() -> egui::IconData {
	let png: &[u8] = include_bytes!("icons/liberl_tool.png");
	match image::load_from_memory(png) {
		Ok(im) => {
			let im = im.to_rgba8();
			egui::IconData { width: im.width(), height: im.height(), rgba: im.into_raw() }
		}
		Err(_) => window_icon(),
	}
}

pub fn run() {
	let opts = eframe::NativeOptions {
		viewport: egui::ViewportBuilder::default()
			.with_title(title())
			.with_inner_size([1000.0, 740.0])
			.with_min_inner_size([900.0, 640.0])
			.with_drag_and_drop(true)
			.with_icon(window_icon_liberl()),
		centered: true,
		..Default::default()
	};
	if let Err(e) = eframe::run_native(title(), opts, Box::new(|cc| Ok(Box::new(App::new(cc))))) {
		eprintln!("{e}");
	}
}

/// Folder structure step: By section creates the section folders in the project (decompiling puts the files
/// into them); As in the game removes empty section folders (folders with files are left alone).
///
/// Шаг «Структура папок»: «По разделам» — создать в папке проекта папки разделов (по ним разборка
/// раскладывает файлы), «Как в игре» — убрать пустые папки разделов (с файлами — не трогаются).
fn apply_sections(proj: &str, on: bool) {
	let proj = std::path::Path::new(proj.trim());
	if proj.as_os_str().is_empty() {
		return;
	}
	for s in liberl_tool::liberl::jobs::SECTIONS {
		let d = proj.join(s);
		if on {
			let _ = std::fs::create_dir_all(&d);
		} else {
			let _ = std::fs::remove_dir(&d);
		}
	}
}
