#![allow(dead_code)]
#[allow(unused_imports)]
use liberl_tool::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use liberl_tool::lang::tr;

use std::path::{Path, PathBuf};

#[derive(Default, Debug)]
pub struct Args {
	pub cmd: String,
	pub game: PathBuf,
	pub title: Option<String>,
	pub proj: PathBuf,
	pub out: PathBuf,
	pub types: Option<String>,
	pub mask: String,
	pub only: Option<Vec<String>>,
	pub changed: Option<bool>,
	pub keep_failed: Option<bool>,
	pub tables_json: bool,
	pub sections: Option<bool>,
	pub dds: bool,
	pub overwrite: bool,
	pub no_check: bool,
	pub free: Vec<String>,
	pub extra: Vec<(String, Option<String>)>,
}

impl Args {
	pub fn has_type(&self, t: &str) -> bool {
		match &self.types {
			Some(v) => v.to_lowercase().contains(t),
			None => t != "other",
		}
	}
	pub fn extra_flag(&self, name: &str) -> bool {
		self.extra.iter().any(|(n, _)| n == name)
	}
	pub fn extra_val(&self, name: &str) -> Option<&str> {
		self.extra.iter().rev().find(|(n, _)| n == name).and_then(|(_, v)| v.as_deref())
	}
}

pub fn parse(args: &[String], vals: &[&str], flags: &[&str]) -> Result<Args, String> {
	let mut a = Args { cmd: args.first().cloned().unwrap_or_default(), ..Default::default() };
	let mut i = 1;
	while i < args.len() {
		let k = args[i].as_str();
		let mut val = || -> Result<String, String> {
			i += 1;
			args.get(i).cloned().ok_or_else(|| lformat!("нет значения у {k}", "no value for {k}"))
		};
		match k {
			"--game" | "--data" => a.game = val()?.into(),
			"--title" => a.title = Some(val()?),
			"--proj" => a.proj = val()?.into(),
			"--out" => a.out = val()?.into(),
			"--types" => a.types = Some(val()?),
			"--mask" => a.mask = val()?,
			"--only" => a.only = Some(val()?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
			"--changed" => a.changed = Some(true),
			"--all" => a.changed = Some(false),
			"--keep-failed" => a.keep_failed = Some(true),
			"--skip-failed" => a.keep_failed = Some(false),
			"--tables-json" => a.tables_json = true,
			"--sections" => a.sections = Some(true),
			"--flat" => a.sections = Some(false),
			"--dds" => a.dds = true,
			"--overwrite" => a.overwrite = true,
			"--no-check" => a.no_check = true,
			x if vals.contains(&x) => {
				let v = val()?;
				a.extra.push((x.to_string(), Some(v)));
			}
			x if flags.contains(&x) => a.extra.push((x.to_string(), None)),
			x if x.starts_with("--") => return Err(lformat!("неизвестный параметр {x}", "unknown parameter {x}")),
			x => a.free.push(x.to_string()),
		}
		i += 1;
	}
	Ok(a)
}

pub const COMMON_USAGE: &str = "\
Common parameters (the same in every Tool):
  --game <game folder or file>  (--data is the same)     --title <game>
  --proj <project folder>       --out <output folder>
  --types scena,tables,textures,other   --mask c0100,t_item*   --only <folders, comma-separated>
  --changed: only changed files | --all: everything
  --keep-failed: copy files that failed to decompile as they are | --skip-failed: skip them
  --tables-json: tables only as .json   --sections | --flat: project by section / as in the game
  --dds: textures as .dds   --overwrite: overwrite changed files   --no-check: no translation check
Commands: decompile, compile, extract (as they are, by mask), file <file> (there and back),
  roundtrip <folder> (decompile and build every file, compare byte for byte)";

pub fn title_arg(args: &[String]) -> Option<&str> {
	match args.iter().position(|x| x == "--title") {
		Some(i) => args.get(i + 1).map(|s| s.as_str()),
		None => args.get(2).map(|s| s.as_str()).filter(|s| !s.starts_with("--")),
	}
}

pub fn walk(d: &Path) -> Vec<PathBuf> {
	fn go(d: &Path, out: &mut Vec<PathBuf>) {
		if let Ok(rd) = std::fs::read_dir(d) {
			for e in rd.flatten() {
				let p = e.path();
				if p.is_dir() { go(&p, out) } else { out.push(p) }
			}
		}
	}
	let mut v = Vec::new();
	go(d, &mut v);
	v.sort();
	v
}

pub fn apply_sections(proj: &Path, names: &[&str], on: bool) {
	if proj.as_os_str().is_empty() {
		return;
	}
	for s in names {
		let d = proj.join(s);
		if on {
			let _ = std::fs::create_dir_all(&d);
		} else {
			let _ = std::fs::remove_dir(&d);
		}
	}
}

#[derive(Default)]
pub struct Roundtrip {
	pub same: usize,
	pub meaning: usize,
	pub diff: usize,
	pub fail: usize,
	pub skip: usize,
}

impl Roundtrip {
	pub fn add(&mut self, f: &Path, orig: &[u8], r: Result<Option<Vec<u8>>, String>) {
		match r {
			Ok(None) => self.skip += 1,
			Ok(Some(o)) if o == orig => self.same += 1,
			Ok(Some(o)) => {
				self.diff += 1;
				lprintln!("DIFF {} ({} -> {} байт)", "DIFF {} ({} -> {} bytes)", f.display(), orig.len(), o.len());
			}
			Err(e) => {
				self.fail += 1;
				println!("FAIL {}: {}", f.display(), e.lines().next().unwrap_or(""));
			}
		}
	}
	pub fn add_meaning(&mut self, f: &Path, orig: usize, new: usize) {
		self.meaning += 1;
		lprintln!("ПО СМЫСЛУ {} ({orig} -> {new} байт, текст тот же)", "SAME MEANING {} ({orig} -> {new} bytes, same text)", f.display());
	}
	pub fn finish(&self) -> i32 {
		if self.same + self.meaning + self.diff + self.fail + self.skip == 0 {
			lprintln!("в папке нет файлов, которые эта программа проверяет — проверено 0", "the folder has no files this program checks: 0 checked");
			return 2;
		}
		if self.meaning > 0 {
			lprintln!("одинаково {}, по смыслу {}, отличается {}, ошибок {}, без текста {}", "same {}, same meaning {}, different {}, errors {}, no text {}", self.same, self.meaning, self.diff, self.fail, self.skip);
		} else {
			lprintln!("одинаково {}, отличается {}, ошибок {}, без текста {}", "same {}, different {}, errors {}, no text {}", self.same, self.diff, self.fail, self.skip);
		}
		if self.diff + self.fail > 0 { 1 } else { 0 }
	}
}
