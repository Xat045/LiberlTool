#![cfg_attr(windows, windows_subsystem = "windows")]
//! LiberlTool: decompiles and builds the remakes The Legend of Heroes: Trails in the Sky 1st Chapter and 2nd Chapter.
//! Scripts #scp, tables #TBL, textures .dds; the archives are .pac (FPAC) in pac\steam, and building rebuilds them.
//! Without parameters it opens the window; with parameters it is a command line tool (see USAGE).
//!
//! LiberlTool — декомпиляция и сборка ремейков The Legend of Heroes: Trails in the Sky 1st Chapter и 2nd Chapter.
//! Скрипты #scp, таблицы #TBL, текстуры .dds; архивы — .pac (FPAC)
//! в pac\steam, а сборка — пересборкой этих архивов.
//! Без параметров открывается окно; с параметрами — командная строка (см. USAGE).

#[allow(unused_imports)]
use liberl_tool::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use liberl_tool::lang::tr;

#[allow(unused_macros)]
macro_rules! trf {
	($ru:literal, $en:literal $(, $a:expr)* $(,)?) => {
		if crate::gui_common::ui_en() { format!($en $(, $a)*) } else { format!($ru $(, $a)*) }
	};
}
mod cli_common;
mod gui_common;
mod liberl_gui;
mod liberl_pick;

use liberl_tool::liberl::game::{self, Game};
use liberl_tool::liberl::jobs::{self, Options};
use liberl_tool::liberl::{dds, pac, scena, tbl};
use std::path::PathBuf;

struct Console;
fn say(a: std::fmt::Arguments) {
	use std::io::Write;
	let _ = writeln!(std::io::stdout(), "{a}");
}

impl jobs::Sink for Console {
	fn log(&self, s: &str) {
		say(format_args!("{s}"))
	}
	fn progress(&self, d: usize, t: usize) {
		say(format_args!("@всего {d}/{t}"))
	}
	fn kind_done(&self, kind: &str) {
		if !kind.is_empty() {
			say(format_args!("@вид {kind}"))
		}
	}
	fn plan(&self, key: &str, shown: &str, files: usize) {
		say(format_args!("@папка {files}\t{key}\t{shown}"))
	}
	fn part_done(&self, key: &str) {
		say(format_args!("@файл {key}"))
	}
}

const USAGE: &str = "\
LiberlTool: decompiles and builds Trails in the Sky 1st Chapter / 2nd Chapter

Without parameters, the program window opens.

Command line:
  LiberlTool decompile --game <game folder or .pac file> --proj <project folder>
             [--title sky1|sky2] [--types scena,tables,textures,other] [--mask t0100,t_name]
             [--overwrite] [--dds] [--tables-json] [--keep-failed]
  LiberlTool compile   --proj <project folder> --out <output folder> --game <game folder>
             [--title sky1|sky2] [--changed] [--no-check]
  LiberlTool extract   --game <game folder> --proj <folder> --mask chr5000*   files from the archives as they are
  LiberlTool roundtrip <folder> [--title sky1|sky2] decompile and build every .dat/.tbl, compare byte for byte
  LiberlTool pack <folder> <output.pac> build a .pac archive from a folder (files as they are)
  LiberlTool ttf <font_us.fnt | font_us.json> --ttf <font.ttf|.otf> --atlas <font_us.png> [--chars ru|all|<letters>]
             letters from a .ttf (FontCreator) at the game font size: <name>_ttf.fnt + <name>_ttf.json and atlas <atlas>_ttf.png
             (for the game and the book editor); --chars ru (default): Russian letters and « » — – … №
  LiberlTool file <file> [sky1|sky2] one file there and back:
             .dat/.tbl/.dds/.fnt -> .json/.xlsx/.png; .json/.xlsx/.png -> .dat/.tbl/.dds/.fnt
             (.xlsx and .png need the original with the same name next to them; the output gets \"_new\", the original is kept)
  (--dds: textures as .dds as they are instead of .png; --tables-json: tables as .json with all fields)

";

fn usage() -> String {
	format!("{USAGE}{}", cli_common::COMMON_USAGE)
}

fn roundtrip(args: &[String]) -> i32 {
	let Some(dir) = args.get(1).filter(|s| !s.starts_with("--")) else {
		leprintln!("не указана папка\n\n{}", "no folder given\n\n{}", usage());
		return 2;
	};
	if let Some(g) = cli_common::title_arg(args).and_then(Game::from_key) {
		game::set(g);
	}
	if !std::path::Path::new(dir).is_dir() {
		leprintln!("нет папки {dir}", "no folder {dir}");
		return 2;
	}
	let mut r = cli_common::Roundtrip::default();
	for f in cli_common::walk(std::path::Path::new(dir)) {
		let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
		if ext != "dat" && ext != "tbl" && ext != "fnt" {
			continue;
		}
		let d = match std::fs::read(&f).map_err(|e| e.to_string()).and_then(|d| if pac::is_lz4_frame(&d) { pac::lz4_unframe(&d) } else { Ok(d) }) {
			Ok(d) => d,
			Err(e) => {
				r.add(&f, &[], Err(e));
				continue;
			}
		};
		let name = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
		let res = if ext == "fnt" {
			liberl_tool::liberl::fnt::decompile(&d).and_then(|j| liberl_tool::liberl::fnt::compile(j.as_bytes()).map(Some))
		} else if ext == "dat" {
			match scena::decompile(&d).and_then(|(j, _)| scena::compile(&j).map(|b| (j, b))) {
				Ok((j, b)) if b != d && scena::decompile(&b).is_ok_and(|(j2, _)| j2 == j) => {
					r.add_meaning(&f, d.len(), b.len());
					continue;
				}
				Ok((_, b)) => Ok(Some(b)),
				Err(e) => Err(e),
			}
		} else {
			tbl::decompile(&d, &name).and_then(|(b, n, _)| if n == 0 { Ok(None) } else { tbl::compile(&b, &d).map(Some) })
		};
		r.add(&f, &d, res);
	}
	r.finish()
}

fn pack(args: &[String]) -> i32 {
	let (Some(dir), Some(out)) = (args.get(1), args.get(2)) else {
		leprintln!("нужно: pack <папка> <выход.pac>", "usage: pack <folder> <output.pac>");
		return 2;
	};
	let root = std::path::Path::new(dir);
	let mut files = Vec::new();
	for p in cli_common::walk(root) {
		match std::fs::read(&p) {
			Ok(d) => files.push((p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/"), d)),
			Err(e) => {
				eprintln!("{}: {e}", p.display());
				return 1;
			}
		}
	}
	if let Err(e) = std::fs::write(out, pac::write(&files)) {
		eprintln!("{out}: {e}");
		return 1;
	}
	lprintln!("{} файлов", "{} files", files.len());
	0
}

fn main() {
	liberl_tool::crash::install("LiberlTool", env!("VER_LIBERLTOOL"));
	let args: Vec<String> = std::env::args().skip(1).collect();
	if args.is_empty() && (cfg!(windows) || std::env::var("KISEKI_GUI").is_ok()) {
		game::set(Game::Sky1);
		liberl_gui::run();
		return;
	}
	#[cfg(windows)]
	unsafe {
		windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
	}
	std::process::exit(cli(args));
}

fn cli(args: Vec<String>) -> i32 {
	let Some(cmd) = args.first().cloned() else {
		println!("{}", usage());
		return 0;
	};
	if cmd == "file" {
		if let Some(g) = cli_common::title_arg(&args).and_then(Game::from_key) {
			game::set(g);
		}
		return single_file(args.get(1).map(PathBuf::from));
	}
	if cmd == "ttf" {
		return ttf_font(&args);
	}
	if cmd == "roundtrip" {
		return roundtrip(&args);
	}
	if cmd == "pack" {
		return pack(&args);
	}
	let mut o = Options {
		game_dir: PathBuf::new(),
		sources: Vec::new(),
		proj_dir: PathBuf::new(),
		out_dir: PathBuf::new(),
		scena: true,
		tables: true,
		textures: true,
		tex_dds: false,
		tables_json: false,
		check: true,
		other: false,
		keep_failed: true,
		mask: String::new(),
		only_changed: true,
		overwrite_edited: false,
		game: None,
		include: None,
		build_only: None,
	};
	let a = match cli_common::parse(&args, &[], &[]) {
		Ok(a) => a,
		Err(e) => {
			eprintln!("{e}\n\n{}", usage());
			return 2;
		}
	};
	if a.game.is_file() {
		o.sources.push(a.game.clone());
		o.game_dir = a.game.parent().map(|p| p.to_path_buf()).unwrap_or_default();
	} else {
		o.game_dir = a.game.clone();
	}
	o.proj_dir = a.proj.clone();
	o.out_dir = a.out.clone();
	o.mask = a.mask.clone();
	(o.scena, o.tables, o.textures, o.other) = (a.has_type("scena"), a.has_type("table"), a.has_type("texture"), a.has_type("other"));
	o.only_changed = a.changed.unwrap_or(true);
	o.keep_failed = a.keep_failed.unwrap_or(true);
	o.overwrite_edited = a.overwrite;
	o.tex_dds = a.dds;
	o.tables_json = a.tables_json;
	o.check = !a.no_check;
	if let Some(v) = &a.title {
		o.game = Game::from_key(v);
		if o.game.is_none() {
			leprintln!("неизвестная игра {v}: sky1, sky2", "unknown game {v}: sky1, sky2");
			return 2;
		}
	}
	if let Some(only) = &a.only.as_ref().map(|v| v.iter().map(|k| k.to_lowercase()).collect::<Vec<_>>()) {
		if cmd == "compile" {
			o.build_only = Some(only.iter().map(|k| if k.ends_with('/') { k.clone() } else { format!("{k}/") }).collect());
		} else {
			o.include = Some(only.clone());
		}
	}
	if cmd == "decompile" && let Some(on) = a.sections {
		cli_common::apply_sections(&o.proj_dir, &jobs::SECTIONS, on);
	}
	let s = match cmd.as_str() {
		"decompile" => jobs::decompile(&o, &Console),
		"compile" => jobs::compile(&o, &Console),
		"extract" => jobs::extract(&o, &Console),
		_ => {
			leprintln!("неизвестная команда {cmd}\n\n{}", "unknown command {cmd}\n\n{}", usage());
			return 2;
		}
	};
	if s.failed > 0 { 1 } else { 0 }
}

/// One file there and back. 2nd Chapter textures may be in an LZ4 frame: it is removed, and put back the same way when building.
///
/// Один файл туда и обратно. Текстуры 2nd Chapter бывают в кадре LZ4 — он снимается и при сборке ставится так же.
fn single_file(f: Option<PathBuf>) -> i32 {
	let Some(f) = f else {
		leprintln!("не указан файл\n\n{}", "no file given\n\n{}", usage());
		return 2;
	};
	let name = f.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
	let read = |p: &std::path::Path| -> Result<Vec<u8>, String> {
		let d = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
		if pac::is_lz4_frame(&d) { pac::lz4_unframe(&d) } else { Ok(d) }
	};
	let orig = |ext: &str| read(&f.with_extension(ext)).map_err(|e| lformat!("нужен оригинал рядом — {e}", "the original is needed next to it: {e}"));
	let r = (|| -> Result<(PathBuf, Vec<u8>), String> {
		let d = read(&f)?;
		if name.ends_with(".fnt") {
			Ok((f.with_extension("json"), liberl_tool::liberl::fnt::decompile(&d)?.into_bytes()))
		} else if name.ends_with(".json") && liberl_tool::liberl::fnt::looks_like(&String::from_utf8_lossy(&d)) {
			Ok((f.with_extension("fnt"), liberl_tool::liberl::fnt::compile(&d)?))
		} else if name.ends_with(".dat") {
			Ok((f.with_extension("json"), scena::decompile(&d)?.0.into_bytes()))
		} else if name.ends_with(".tbl") {
			Ok((f.with_extension("xlsx"), tbl::decompile(&d, &name)?.0))
		} else if name.ends_with(".dds") {
			Ok((f.with_extension("png"), dds::decompile(&d)?.png))
		} else if name.ends_with(".json") {
			Ok((f.with_extension("dat"), scena::compile(&String::from_utf8_lossy(&d))?))
		} else if name.ends_with(".xlsx") {
			Ok((f.with_extension("tbl"), tbl::compile_checked(&d, &orig("tbl")?)?.0))
		} else if name.ends_with(".png") {
			let o = orig("dds")?;
			let framed = std::fs::read(f.with_extension("dds")).map(|x| pac::is_lz4_frame(&x)).unwrap_or(false);
			let out = dds::compile(&d, &o)?.0;
			Ok((f.with_extension("dds"), if framed { pac::lz4_frame(&out) } else { out }))
		} else {
			Err(tr("неизвестный тип файла: нужен .dat, .tbl, .dds, .fnt, .json, .xlsx или .png", "unknown file type: expected .dat, .tbl, .dds, .fnt, .json, .xlsx or .png").into())
		}
	})();
	match r.and_then(|(p, d)| {
		let p = if p.exists() && (name.ends_with(".xlsx") || name.ends_with(".png") || name.ends_with(".json") || name.ends_with(".fnt")) {
			p.with_file_name(format!("{}_new.{}", p.file_stem().unwrap_or_default().to_string_lossy(), p.extension().unwrap_or_default().to_string_lossy()))
		} else {
			p
		};
		std::fs::write(&p, d).map(|_| p).map_err(|e| e.to_string())
	}) {
		Ok(p) => {
			println!("{}", p.display());
			0
		}
		Err(e) => {
			leprintln!("ошибка: {e}", "error: {e}");
			1
		}
	}
}

fn ttf_font(args: &[String]) -> i32 {
	let a = match cli_common::parse(args, &["--ttf", "--chars", "--atlas"], &[]) {
		Ok(a) => a,
		Err(e) => {
			eprintln!("{e}\n\n{}", usage());
			return 2;
		}
	};
	let (Some(f), Some(ttf), Some(atlas)) = (a.free.first().map(PathBuf::from), a.extra_val("--ttf"), a.extra_val("--atlas")) else {
		leprintln!("нужны шрифт (font_us.fnt или font_us.json), --ttf <файл> и --atlas <font_us.png>\n\n{}", "a font (font_us.fnt or font_us.json), --ttf <file> and --atlas <font_us.png> are needed\n\n{}", usage());
		return 2;
	};
	match liberl_tool::liberl::fnt::ttf_files(&f, std::path::Path::new(atlas), std::path::Path::new(ttf), a.extra_val("--chars").unwrap_or("ru")) {
		Ok((out, png, n)) => {
			lprintln!("букв из .ttf: {n} -> {} (+ .fnt), атлас {}", "letters from .ttf: {n} -> {} (+ .fnt), atlas {}", out.display(), png.display());
			0
		}
		Err(e) => {
			eprintln!("{}: {e}", f.display());
			1
		}
	}
}
