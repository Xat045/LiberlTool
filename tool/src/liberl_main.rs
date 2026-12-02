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

mod gui_common;
mod liberl_gui;
mod liberl_pick;

use liberl_tool::liberl::game::{self, Game};
use liberl_tool::liberl::jobs::{self, Options};
use liberl_tool::liberl::{dds, pac, scena, tbl};
use std::path::PathBuf;

struct Console;
impl jobs::Sink for Console {
	fn log(&self, s: &str) {
		println!("{s}")
	}
	fn progress(&self, _d: usize, _t: usize) {}
}

const USAGE: &str = "\
LiberlTool: decompiles and builds the files of Trails in the Sky 1st Chapter / 2nd Chapter

Without parameters, the program window opens.

Command line:
  LiberlTool decompile --game <game folder or .pac file> --proj <project folder>
             [--title sky1|sky2] [--types scena,tables,textures,other] [--mask t0100,t_name]
             [--overwrite] [--dds] [--tables-json] [--keep-failed]
  LiberlTool compile   --proj <project folder> --out <output folder> --game <game folder>
             [--title sky1|sky2] [--changed] [--no-check]
  LiberlTool extract   --game <game folder> --proj <folder> --mask chr5000*   files from the archives as they are
  LiberlTool file <file> [sky1|sky2]   one file there and back:
             .dat/.tbl/.dds -> .json/.xlsx/.png; .json/.xlsx/.png -> .dat/.tbl/.dds
             (.xlsx and .png need the original with the same name next to them; the result gets \"_new\", the original is kept)
  (--dds keeps textures as .dds instead of .png; --tables-json writes tables to .json with all fields)";

fn main() {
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
		println!("{USAGE}");
		return 0;
	};
	if cmd == "file" {
		if let Some(g) = args.get(2).and_then(|s| Game::from_key(s)) {
			game::set(g);
		}
		return single_file(args.get(1).map(PathBuf::from));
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
		keep_failed: false,
		mask: String::new(),
		only_changed: false,
		overwrite_edited: false,
		game: None,
		include: None,
		build_only: None,
	};
	let mut i = 1;
	while i < args.len() {
		let a = args[i].clone();
		let mut val = || {
			i += 1;
			args.get(i).cloned().unwrap_or_default()
		};
		match a.as_str() {
			"--game" => {
				let g: PathBuf = val().into();
				if g.is_file() {
					o.sources.push(g.clone());
					o.game_dir = g.parent().map(|p| p.to_path_buf()).unwrap_or_default();
				} else {
					o.game_dir = g;
				}
			}
			"--proj" => o.proj_dir = val().into(),
			"--out" => o.out_dir = val().into(),
			"--mask" => o.mask = val(),
			"--types" => {
				let t = val().to_lowercase();
				o.scena = t.contains("scena");
				o.tables = t.contains("table");
				o.textures = t.contains("texture");
				o.other = t.contains("other");
			}
			"--title" => {
				let v = val();
				o.game = Game::from_key(&v);
				if o.game.is_none() {
					leprintln!("неизвестная игра {v}: sky1, sky2", "unknown game {v}: sky1, sky2");
					return 2;
				}
			}
			"--changed" => o.only_changed = true,
			"--overwrite" => o.overwrite_edited = true,
			"--dds" => o.tex_dds = true,
			"--tables-json" => o.tables_json = true,
			"--keep-failed" => o.keep_failed = true,
			"--no-check" => o.check = false,
			x => {
				leprintln!("неизвестный параметр {x}\n\n{USAGE}", "unknown parameter {x}\n\n{USAGE}");
				return 2;
			}
		}
		i += 1;
	}
	let s = match cmd.as_str() {
		"decompile" => jobs::decompile(&o, &Console),
		"compile" => jobs::compile(&o, &Console),
		"extract" => jobs::extract(&o, &Console),
		_ => {
			leprintln!("неизвестная команда {cmd}\n\n{USAGE}", "unknown command {cmd}\n\n{USAGE}");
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
		leprintln!("не указан файл\n\n{USAGE}", "no file given\n\n{USAGE}");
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
		if name.ends_with(".dat") {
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
			Err(tr("неизвестный тип файла: нужен .dat, .tbl, .dds, .json, .xlsx или .png", "unknown file type: expected .dat, .tbl, .dds, .json, .xlsx or .png").into())
		}
	})();
	match r.and_then(|(p, d)| {
		let p = if p.exists() && (name.ends_with(".xlsx") || name.ends_with(".png") || name.ends_with(".json")) {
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
