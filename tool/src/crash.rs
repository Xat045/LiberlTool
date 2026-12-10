//! Crash report: if the program crashes, "crash_report.txt" appears next to the exe (reason, place in the code, call stack,
//! version); it can be sent to the author. A crash of the main thread (the window will close) also shows a window saying where
//! the report is. Crashes in worker threads are caught by the program itself and written to the window's log; for them the file
//! is only appended, without a window.
//!
//! Отчёт о падении: если программа упала, рядом с exe появляется «crash_report.txt» (причина, место в коде,
//! стек вызовов, версия) — его можно прислать автору. Падение главного потока (окно закроется) — ещё и окно с
//! сообщением, где лежит отчёт. Падения в рабочих потоках программа ловит сама и пишет в журнал
//! окна — для них только дописывается файл, без окна.

#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
use std::io::Write;
use std::path::PathBuf;

pub const FILE: &str = "crash_report.txt";

/// Where to write: next to the exe if it is writable, otherwise to the Windows temporary folder.
///
/// Куда писать: рядом с exe, если туда можно писать, иначе во временную папку Windows.
fn report_path() -> PathBuf {
	let near = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(FILE)));
	if let Some(p) = near {
		if std::fs::OpenOptions::new().create(true).append(true).open(&p).is_ok() {
			return p;
		}
	}
	std::env::temp_dir().join(FILE)
}

/// Report text (without the stack; the handler adds it).
///
/// Текст отчёта (без стека — его добавляет обработчик).
pub fn report_text(program: &str, version: &str, thread: &str, message: &str, location: &str) -> String {
	let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
	lformat!("=== {program} {version} — падение\r\nвремя (UTC, секунды с 1970): {secs}\r\nсистема: {} {}\r\nпоток: {thread}\r\nпричина: {message}\r\nместо: {location}\r\n", "=== {program} {version} crash\r\ntime (UTC, seconds since 1970): {secs}\r\nsystem: {} {}\r\nthread: {thread}\r\nreason: {message}\r\nlocation: {location}\r\n",
		std::env::consts::OS,
		std::env::consts::ARCH
	)
}

/// Turn on the crash report. Call it as the first line of each program's `main()`.
///
/// Включить отчёт о падении. Вызывать первой строкой `main()` каждой программы.
pub fn install(program: &'static str, version: &'static str) {
	std::panic::set_hook(Box::new(move |info| {
		let message = info
			.payload()
			.downcast_ref::<&str>()
			.map(|s| s.to_string())
			.or_else(|| info.payload().downcast_ref::<String>().cloned())
			.unwrap_or_else(|| tr("(без текста)", "(no text)").into());
		let location = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
		let cur = std::thread::current();
		let thread = cur.name().unwrap_or(tr("без имени", "unnamed")).to_string();
		let mut text = report_text(program, version, &thread, &message, &location);
		text.push_str(tr("стек:\r\n", "stack:\r\n"));
		text.push_str(&std::backtrace::Backtrace::force_capture().to_string().replace('\n', "\r\n"));
		text.push_str("\r\n\r\n");
		let path = report_path();
		let saved = std::fs::OpenOptions::new().create(true).append(true).open(&path).and_then(|mut f| f.write_all(text.as_bytes())).is_ok();
		eprintln!("{program}: {message} ({location})");
		if thread == "main" {
			show_box(program, &message, saved.then_some(&path));
		}
	}));
}

#[cfg(windows)]
fn show_box(program: &str, message: &str, path: Option<&PathBuf>) {
	use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
	let where_ = match path {
		Some(p) => format!("Отчёт сохранён:\n{}\n\nПришлите этот файл автору программы.\nReport saved — please send this file to the author.", p.display()),
		None => tr("Отчёт сохранить не удалось.", "The report could not be saved.").into(),
	};
	let body = format!("Программа {program} упала и будет закрыта.\n{program} crashed and will close.\n\nПричина: {message}\n\n{where_}");
	let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
	let (b, t) = (w(&body), w(program));
	unsafe { MessageBoxW(std::ptr::null_mut(), b.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR) };
}

#[cfg(not(windows))]
fn show_box(_program: &str, _message: &str, _path: Option<&PathBuf>) {}
