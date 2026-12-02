#[allow(unused_imports)]
use crate::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use crate::lang::tr;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game {
	Sky1,
	Sky2,
}

static CURRENT: AtomicU8 = AtomicU8::new(3);

impl Game {
	pub fn name(self) -> &'static str {
		match self {
			Game::Sky1 => "Trails in the Sky 1st Chapter",
			Game::Sky2 => "Trails in the Sky 2nd Chapter",
		}
	}
	pub fn schema_tag(self) -> &'static str {
		match self {
			Game::Sky1 => "Sora1",
			Game::Sky2 => "Sora2",
		}
	}
	fn code(self) -> u8 {
		match self {
			Game::Sky1 => 3,
			Game::Sky2 => 4,
		}
	}
	pub fn from_code(c: u8) -> Game {
		if c == 4 { Game::Sky2 } else { Game::Sky1 }
	}
	pub fn key(self) -> &'static str {
		match self {
			Game::Sky1 => "sky1",
			Game::Sky2 => "sky2",
		}
	}
	pub fn from_key(s: &str) -> Option<Game> {
		let s = s.trim().to_lowercase().replace([' ', '-', '_'], "");
		Some(match s.as_str() {
			"sky1" | "sky1st" | "sora1" | "sora1st" | "liberl1" => Game::Sky1,
			"sky2" | "sky2nd" | "sora2" | "sora2nd" | "liberl2" => Game::Sky2,
			_ => return None,
		})
	}
}

pub fn set(g: Game) {
	CURRENT.store(g.code(), Ordering::Relaxed)
}

pub fn current() -> Game {
	Game::from_code(CURRENT.load(Ordering::Relaxed))
}

pub fn detect(dir: &Path) -> Option<Game> {
	let mut d = Some(dir);
	for _ in 0..3 {
		let Some(p) = d else { break };
		if let Some(g) = detect_here(p) {
			return Some(g);
		}
		d = p.parent();
	}
	None
}

fn detect_here(p: &Path) -> Option<Game> {
	if let Ok(s) = std::fs::read_to_string(marker(p))
		&& let Some(g) = Game::from_key(&s) {
			return Some(g);
		}
	let has = |n: &str| p.join(n).exists();
	if has("sora_2nd.exe") {
		return Some(Game::Sky2);
	}
	if has("sora_1st.exe") {
		return Some(Game::Sky1);
	}
	if p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("steam")) && has("script.pac") {
		return p.parent().and_then(|x| x.parent()).and_then(detect_here);
	}
	let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
	let norm: String = name.chars().filter(|c| !matches!(c, ' ' | '-' | '_' | '.')).collect();
	if name.contains("2nd") || norm.contains("sky2") {
		return Some(Game::Sky2);
	}
	if name.contains("1st") || norm.contains("sky1") || name.contains("liberl") {
		return Some(Game::Sky1);
	}
	let mut found: Option<Game> = None;
	let mut stack = vec![(p.to_path_buf(), 0)];
	while let Some((d, depth)) = stack.pop() {
		if let Some(g) = std::fs::read_to_string(marker(&d)).ok().and_then(|s| Game::from_key(&s)) {
			if found.is_some_and(|f| f != g) {
				return None;
			}
			found = Some(g);
			continue;
		}
		if depth < 3 {
			for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
				if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
					stack.push((e.path(), depth + 1));
				}
			}
		}
	}
	found
}

pub fn marker(dir: &Path) -> std::path::PathBuf {
	let new = dir.join(".kiseki_game.txt");
	if new.is_file() { new } else { dir.join(".kai_game.txt") }
}

pub fn remember(proj: &Path, g: Game) {
	let _ = std::fs::write(proj.join(".kiseki_game.txt"), g.key());
	let _ = std::fs::remove_file(proj.join(".kai_game.txt"));
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn detect_by_folders_and_names() {
		let root = std::env::temp_dir().join(format!("sky_game_test_{}", std::process::id()));
		let mk = |rel: &str| {
			let p = root.join(rel);
			std::fs::create_dir_all(&p).unwrap();
			p
		};
		assert_eq!(detect(&mk("Sky-2 Remake")), Some(Game::Sky2));
		assert_eq!(detect(&mk("Trails in the Sky 1st Chapter")), Some(Game::Sky1));
		let g = mk("Game");
		std::fs::write(g.join("sora_2nd.exe"), b"").unwrap();
		assert_eq!(detect(&mk("Game/pac/steam")), Some(Game::Sky2));
		let _ = std::fs::remove_dir_all(&root);
	}
}
