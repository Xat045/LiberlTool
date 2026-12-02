//! Run log of a decompile or build.
//!
//! Журнал разборки / сборки.

#[allow(unused_imports)]
use crate::lang::tr;
use std::path::PathBuf;

/// Local date and time: ("2026-11-17", "18-40-05").
///
/// Местные дата и время: («2026-11-17», «18-40-05»).
fn now() -> (String, String) {
	#[cfg(windows)]
	{
		let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
		unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
		(format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay), format!("{:02}-{:02}-{:02}", t.wHour, t.wMinute, t.wSecond))
	}
	#[cfg(not(windows))]
	{
		let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
		let (d, r) = (s / 86400, s % 86400);
		(format!("day-{d}"), format!("{:02}-{:02}-{:02}", r / 3600, r % 3600 / 60, r % 60))
	}
}

/// Log of each run: `<program folder>\LOG\LOG.txt`, appended at the end.
/// At the top the summary and the 10 slowest files, below all files with their times (in order), then the log lines.
///
/// Журнал каждого запуска: `<папка программы>\LOG\LOG.txt`, дописывается в конец.
/// Сверху — итог и 10 самых долгих файлов, ниже — все файлы со временем (в порядке, как шли), затем строки журнала.
pub fn append_run(program: &str, action: &str, game: &str, lines: &[String], times: &[(String, std::time::Duration)], total: std::time::Duration) -> Option<PathBuf> {
	let dir = std::env::current_exe().ok()?.parent()?.join("LOG");
	std::fs::create_dir_all(&dir).ok()?;
	let path = dir.join("LOG.txt");
	let (day, time) = now();
	let sec = |d: std::time::Duration| format!("{:.3} {}", d.as_secs_f64(), tr("с", "s"));
	let mut t = format!("════════ {program} — {action} — {game} — {day} {} — {} {}, {} {}\r\n", time.replace('-', ":"), tr("всего", "total"), sec(total), tr("файлов", "files"), times.len());
	if !times.is_empty() {
		let mut top: Vec<&(String, std::time::Duration)> = times.iter().collect();
		top.sort_by(|a, b| b.1.cmp(&a.1));
		t.push_str(tr("Самые долгие:\r\n", "Slowest:\r\n"));
		for (n, d) in top.iter().take(10) {
			t.push_str(&format!("  {:>10}  {n}\r\n", sec(*d)));
		}
		t.push_str(tr("Все файлы:\r\n", "All files:\r\n"));
		for (n, d) in times {
			t.push_str(&format!("  {:>10}  {n}\r\n", sec(*d)));
		}
	}
	t.push_str(tr("Журнал:\r\n", "Log:\r\n"));
	for l in lines {
		t.push_str(&format!("  {}\r\n", l.replace('\n', "\r\n  ")));
	}
	t.push_str("\r\n");
	use std::io::Write;
	let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
	f.write_all(t.as_bytes()).ok()?;
	Some(path)
}
