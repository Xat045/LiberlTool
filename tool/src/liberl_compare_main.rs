#![cfg_attr(windows, windows_subsystem = "windows")]
#[allow(unused_imports)]
use liberl_tool::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use liberl_tool::lang::tr;

mod liberl_compare_gui;
mod gui_common;
mod extra;
mod liberl_buttons;

fn main() {
	liberl_tool::liberl::game::set(liberl_tool::liberl::game::Game::Sky1);
	let args: Vec<String> = std::env::args().skip(1).collect();
	if args.is_empty() {
		liberl_compare_gui::run_main();
		return;
	}
	#[cfg(windows)]
	unsafe {
		windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
	}
	if args.len() < 3 {
		lprintln!("LiberlCompare <английская папка> <русская папка> <поиск>", "LiberlCompare <English folder> <Russian folder> <search>");
		return;
	}
	use liberl_tool::liberl::compare;
	let t = std::time::Instant::now();
	let d = compare::load_cached(args[0].as_ref(), args[1].as_ref(), &|_, _| {}, None);
	let both = d.pairs.iter().filter(|p| p.en.is_some() && p.ru.is_some()).count();
	let only_en = d.pairs.iter().filter(|p| p.ru.is_none()).count();
	let only_ru = d.pairs.iter().filter(|p| p.en.is_none()).count();
	lprintln!("файлов {}, строк {} (пары {both}, только англ {only_en}, только рус {only_ru}), {:.1} с", "{} files, {} lines (pairs {both}, English only {only_en}, Russian only {only_ru}), {:.1} s", d.files.len(), d.pairs.len(), t.elapsed().as_secs_f32());
	for w in &d.warnings {
		println!("⚠ {w}");
	}
	let (hits, total) = compare::search(&d, &args[2], 0, false, 10);
	lprintln!("найдено {total}", "found {total}");
	for i in hits {
		let p = &d.pairs[i];
		println!("[{} {}]\n  EN: {}\n  RU: {}", p.file, p.id, p.en.as_ref().map(|s| compare::clean(&s.text, false)).unwrap_or("—".into()), p.ru.as_ref().map(|s| compare::clean(&s.text, false)).unwrap_or("—".into()));
	}
}
