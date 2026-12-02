#[allow(unused_imports)]
use liberl_tool::{leprintln, lformat, lprintln};
#[allow(unused_imports)]
use liberl_tool::lang::tr;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

pub const SENT0: u32 = 0xF0000;
pub const ATLAS_MAX: u32 = 441;

pub fn games() -> &'static [(&'static str, &'static str)] {
	&SKY_GAMES
}

pub fn is_atlas(n: u32) -> bool {
	n < ATLAS_MAX
}

pub fn code_label(n: u32) -> String {
	format!("<I{n}>")
}

pub fn devices() -> [&'static str; 6] {
	sky_devices()
}

pub fn pad_table() -> Vec<(&'static str, &'static str)> {
	vec![
	("south", tr("нижняя", "bottom")),
	("east", tr("правая", "right")),
	("west", tr("левая", "left")),
	("north", tr("верхняя", "top")),
	("L1", "L1"),
	("R1", "R1"),
	("L2", "L2"),
	("R2", "R2"),
	("L3", "L3"),
	("R3", "R3"),
	("LS", tr("левый стик", "left stick")),
	("RS", tr("правый стик", "right stick")),
	("up", tr("крест. ↑", "D-pad ↑")),
	("down", tr("крест. ↓", "D-pad ↓")),
	("left", tr("крест. ←", "D-pad ←")),
	("right", tr("крест. →", "D-pad →")),
	("dpadLR", tr("крест. ←→", "D-pad ←→")),
	("dpadUD", tr("крест. ↑↓", "D-pad ↑↓")),
	("dpad", tr("крестовина", "D-pad")),
	("view", "View / −"),
	("menu", "Menu / +"),
]
}

pub fn keys() -> Vec<(String, u32, u32)> {
	keys_sky()
}

pub fn default_pad(n: u32) -> Option<&'static str> {
	default_pad_sky(n)
}

pub fn action_name(n: u32) -> Option<&'static str> {
	action_name_sky(n)
}

pub struct Buttons {
	pub on: bool,
	pub device: usize,
	pub game_dir: String,
	pub pad: BTreeMap<u32, String>,
	pub kb: BTreeMap<u32, String>,
	icons: Option<image::RgbaImage>,
	prompts: Option<image::RgbaImage>,
	loaded_from: String,
	cache: HashMap<String, Option<(TextureHandle, f32)>>,
	aspects: std::cell::RefCell<HashMap<String, f32>>,
	nonempty: std::cell::RefCell<HashMap<String, bool>>,
	pub status: String,
}

pub fn map_file() -> &'static str {
	"LiberlCompare_buttons.txt"
}

pub use liberl_tool::pack;

pub fn icons_root() -> PathBuf {
	crate::gui_common::exe_dir().join(tr("Значки", "Icons"))
}


impl Buttons {
	pub fn new(on: bool, device: usize, game_dir: String) -> Buttons {
		let mut b = Buttons { on, device: device.min(sky_devices().len() - 1), game_dir, pad: BTreeMap::new(), kb: BTreeMap::new(), icons: None, prompts: None, loaded_from: String::new(), cache: HashMap::new(), aspects: Default::default(), nonempty: Default::default(), status: String::new() };
		b.read_map();
		b
	}

	fn read_map(&mut self) {
		let Ok(s) = std::fs::read_to_string(crate::gui_common::exe_dir().join(map_file())) else { return };
		for l in s.lines() {
			let l = l.trim();
			if l.starts_with('#') || l.is_empty() {
				continue;
			}
			let Some((a, b)) = l.split_once('=') else { continue };
			let (a, b) = (a.trim(), b.trim().to_string());
			if let Some(n) = a.strip_suffix("kb").map(str::trim).and_then(|x| x.parse::<u32>().ok()) {
				self.kb.insert(n, b);
			} else if let Ok(n) = a.parse::<u32>() {
				self.pad.insert(n, b);
			}
		}
	}

	pub fn save_map(&self) {
		let mut s = String::from(tr("# Сверка: какая кнопка у кодов <I900…> в тексте (только для показа в Сверке)\n# 912 = R3     — кнопка геймпада по месту (south/east/west/north, L1, R1, L2, R2, L3, R3, LS, RS, up/down/left/right, dpad, view, menu)\n# 912 kb = Q   — клавиша на клавиатуре\n", "# Compare: which button the <I900…> codes in the text use (only for display in Compare)\n# 912 = R3     - a gamepad button by position (south/east/west/north, L1, R1, L2, R2, L3, R3, LS, RS, up/down/left/right, dpad, view, menu)\n# 912 kb = Q   - a keyboard key\n"));
		for (n, k) in &self.pad {
			s.push_str(&format!("{n} = {k}\n"));
		}
		for (n, k) in &self.kb {
			s.push_str(&format!("{n} kb = {k}\n"));
		}
		let _ = std::fs::write(crate::gui_common::exe_dir().join(map_file()), s);
	}

	pub fn ensure_loaded(&mut self) {
		if !SKY_GAMES.iter().any(|g| g.1 == self.game_dir.trim()) {
			let l = self.game_dir.to_lowercase().replace([' ', '_'], "-");
			self.game_dir = if l.contains("sky-2") || l.contains("2nd") {
				"Sky-2"
			} else if l.contains("sky-1") || l.contains("1st") {
				"Sky-1"
			} else if liberl_tool::liberl::game::current() == liberl_tool::liberl::game::Game::Sky2 {
				"Sky-2"
			} else {
				"Sky-1"
			}
			.into();
		}
		let dir = self.game_dir.trim().to_string();
		if dir == self.loaded_from {
			return;
		}
		self.loaded_from = dir.clone();
		self.cache.clear();
		self.aspects.borrow_mut().clear();
		self.nonempty.borrow_mut().clear();
		self.icons = None;
		self.prompts = None;
		let d = icons_root().join(&dir);
		let in_pack = pack::has_game(&dir);
		let missing = !in_pack && !d.is_dir();
		let no_icons = lformat!("Нет файла «{}» рядом с программой — распакуйте архив Сверки целиком.", "The file \'{}\' is not next to the program: unpack the whole LiberlCompare archive.", pack::FILE);

		let file = |name: &str| -> Option<image::RgbaImage> {
			let b = if in_pack { pack::get(name)? } else { std::fs::read(icons_root().join(name)).ok()? };
			image::load_from_memory(&b).ok().map(|i| i.to_rgba8())
		};
		self.icons = file(&format!("{dir}/icons.png"));
		self.prompts = file(&format!("{dir}/icons_button.png"));
		let yes = |b: bool| if b { tr("найдена", "found") } else { tr("не найдена", "not found") };
		self.status = if missing {
			no_icons
		} else {
			lformat!("icons.png (предметы, статусы, «!») — {} · icons_button.png (кнопки и клавиши) — {}", "icons.png (items, statuses, \'!\'): {} · icons_button.png (buttons and keys): {}", yes(self.icons.is_some()), yes(self.prompts.is_some()))
		};
	}
	pub fn drawable(&self, n: u32) -> bool {
		if is_atlas(n) {

			self.icons.is_some()
		} else if self.device == 5 {
			self.prompts.is_some() && self.kb_of(n).is_some()
		} else {
			self.prompts.is_some() && self.pad_of(n).is_some()
		}
	}

	pub fn pad_of(&self, n: u32) -> Option<String> {
		self.pad.get(&n).cloned().or_else(|| default_pad(n).map(str::to_string))
	}

	pub fn is_custom(&self, n: u32) -> bool {
		if self.device == 5 { self.kb.contains_key(&n) } else { self.pad.contains_key(&n) }
	}

	pub fn kb_of(&self, n: u32) -> Option<String> {
		self.kb.get(&n).cloned()
	}

	pub fn ready(&self) -> bool {
		self.icons.is_some() || self.prompts.is_some()
	}

	fn src_img(&self, src: u8) -> Option<&image::RgbaImage> {
		if src == 0 { self.icons.as_ref() } else { self.prompts.as_ref() }
	}

	pub fn changed(&mut self) {
		self.cache.retain(|k, _| k.starts_with("i:"));
		self.aspects.borrow_mut().retain(|k, _| k.starts_with("i:"));
	}

	fn locate(&self, n: u32) -> Option<Located> {
		if n < ATLAS_MAX {

			return Some((format!("i:{n}"), vec![((n % 21) * 48, (n / 21) * 48, 48, 48)], 0));
		}
		let key = if self.device == 5 { format!("k:{}", self.kb_of(n)?) } else { format!("p:{}:{}", self.device, self.pad_of(n)?) };
		let rects = Self::cells_of(&key)?;
		Some((key.clone(), rects, Self::key_src(&key)))
	}

	fn key_src(key: &str) -> u8 {
		if key.starts_with("k:") { 2 } else { 1 }

	}

	fn cells_of(key: &str) -> Option<Vec<(u32, u32, u32, u32)>> {
		let (pre, body) = if let Some(b) = key.strip_prefix("k:") {
			("k:".to_string(), b)
		} else {
			let mut it = key.splitn(3, ':');
			let p = it.next()?;
			let d = it.next()?;
			(format!("{p}:{d}:"), it.next()?)
		};
		let mut v = Vec::new();
		for p in split_combo(body) {
			let (r, c, w) = if pre == "k:" {
				keys_sky().into_iter().find(|x| x.0 == p).map(|x| (x.1, x.2, 1))?
			} else {
				let dev: usize = pre.trim_end_matches(':').rsplit(':').next()?.parse().ok()?;
				let (r, c, w) = sky_pad_cell(&p)?;
				(SKY_SET_ROW[dev.min(4)] + r, c, w)
			};
			v.push((c * 48, r * 48, w * 48, 48));
		}
		Some(v)
	}

	pub fn aspect(&self, n: u32) -> f32 {
		let Some((key, rects, src)) = self.locate(n) else { return 1.0 };
		if let Some(a) = self.aspects.borrow().get(&key) {
			return *a;
		}
		let img = self.src_img(src);
		let a = img.and_then(|img| Self::compose(img, &rects)).map(|t| t.width() as f32 / t.height() as f32).unwrap_or(1.0);
		self.aspects.borrow_mut().insert(key, a);
		a
	}

	fn trimmed(img: &image::RgbaImage, x: u32, y: u32, w: u32, h: u32) -> Option<image::RgbaImage> {
		if x + w > img.width() || y + h > img.height() {
			return None;
		}
		let sub = image::imageops::crop_imm(img, x, y, w, h).to_image();
		let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
		for (px, py, p) in sub.enumerate_pixels() {
			if p[3] > 8 {
				x0 = x0.min(px);
				y0 = y0.min(py);
				x1 = x1.max(px + 1);
				y1 = y1.max(py + 1);
			}
		}
		if x1 <= x0 || y1 <= y0 {
			return None;
		}
		Some(image::imageops::crop_imm(&sub, x0, y0, x1 - x0, y1 - y0).to_image())
	}

	fn compose(img: &image::RgbaImage, rects: &[(u32, u32, u32, u32)]) -> Option<image::RgbaImage> {
		let parts: Vec<image::RgbaImage> = rects.iter().map(|&(x, y, w, h)| Self::trimmed(img, x, y, w, h)).collect::<Option<_>>()?;
		if parts.len() == 1 {
			return parts.into_iter().next();
		}
		let h = parts.iter().map(|p| p.height()).max()?;
		let plus = (h * 5 / 10).max(6);
		let gap = (h / 12).max(2);
		let w: u32 = parts.iter().map(|p| p.width()).sum::<u32>() + (parts.len() as u32 - 1) * (plus + 2 * gap);
		let mut out = image::RgbaImage::new(w, h);
		let mut x = 0;
		for (i, p) in parts.iter().enumerate() {
			if i > 0 {
				let cx = x + gap + plus / 2;
				let cy = h / 2;
				let t = (plus / 6).max(2);
				for yy in cy.saturating_sub(plus / 2)..(cy + plus / 2).min(h) {
					for xx in cx.saturating_sub(plus / 2)..(cx + plus / 2).min(w) {
						let on_v = xx + t / 2 >= cx && xx < cx + t - t / 2;
						let on_h = yy + t / 2 >= cy && yy < cy + t - t / 2;
						if on_v || on_h {
							out.put_pixel(xx, yy, image::Rgba([140, 140, 150, 255]));
						}
					}
				}
				x += plus + 2 * gap;
			}
			let dy = (h - p.height()) / 2;
			image::imageops::overlay(&mut out, p, x as i64, dy as i64);
			x += p.width();
		}
		Some(out)
	}

	fn upload_img(ctx: &egui::Context, name: &str, t: &image::RgbaImage) -> (TextureHandle, f32) {
		let ci = ColorImage::from_rgba_unmultiplied([t.width() as usize, t.height() as usize], t.as_raw());
		let tex = ctx.load_texture(name, ci, TextureOptions::LINEAR);
		(tex, t.width() as f32 / t.height() as f32)
	}

	pub fn icon(&mut self, ctx: &egui::Context, n: u32) -> Option<(TextureHandle, f32)> {
		let (key, rects, src) = self.locate(n)?;
		if let Some(v) = self.cache.get(&key) {
			return v.clone();
		}
		let img = self.src_img(src);
		let v = img.and_then(|img| Self::compose(img, &rects)).map(|t| Self::upload_img(ctx, &key, &t));
		self.cache.insert(key, v.clone());
		v
	}

	pub fn cell(&mut self, ctx: &egui::Context, key: &str) -> Option<(TextureHandle, f32)> {
		if let Some(v) = self.cache.get(key) {
			return v.clone();
		}
		let img = self.src_img(Self::key_src(key))?;
		let v = Self::cells_of(key).and_then(|r| Self::compose(img, &r)).map(|t| Self::upload_img(ctx, key, &t));
		self.cache.insert(key.to_string(), v.clone());
		v
	}

	pub fn label(&self, n: u32) -> Option<String> {
		if self.device == 5 {
			self.kb_of(n)
		} else {
			self.pad_of(n).map(|k| split_combo(&k).iter().map(|p| pad_table().iter().find(|x| x.0 == p).map(|x| x.1.to_string()).unwrap_or(p.clone())).collect::<Vec<_>>().join("+"))
		}
	}
}

pub fn split_combo(s: &str) -> Vec<String> {
	let mut v: Vec<String> = Vec::new();
	for seg in s.split('+') {
		if seg.trim().is_empty() {
			if let Some(last) = v.last_mut() {
				last.push('+');
			}
		} else {
			v.push(seg.trim().to_string());
		}
	}
	v.iter_mut().for_each(|x| {
		if x.ends_with('+') && !x.ends_with(" +") {
			x.insert(x.len() - 1, ' ');
		}
	});
	if v.is_empty() {
		v.push(s.to_string());
	}
	v
}

pub fn mark_codes(s: &str) -> String {
	let mut out = String::with_capacity(s.len());
	let mut rest = s;
	while let Some(p) = rest.find("<I") {
		out.push_str(&rest[..p]);
		let after = &rest[p + 2..];
		let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
		if !digits.is_empty() && after[digits.len()..].starts_with('>')
			&& let Some(ch) = digits.parse::<u32>().ok().filter(|&n| n < 0xFFFF).and_then(|n| char::from_u32(SENT0 + n)) {
				out.push(ch);
				rest = &after[digits.len() + 1..];
				continue;
			}
		out.push_str("<I");
		rest = after;
	}
	out.push_str(rest);
	out
}

pub fn has_codes(s: &str) -> bool {
	s.contains("<I")
}

pub fn code_of(c: char) -> Option<u32> {
	let v = c as u32;
	(SENT0..SENT0 + 0xFFFF).contains(&v).then(|| v - SENT0)
}

pub fn scan(texts: impl Iterator<Item = String>) -> BTreeMap<u32, (usize, String)> {
	let mut m: BTreeMap<u32, (usize, String)> = BTreeMap::new();
	for t in texts {
		let marked = mark_codes(&t);
		if !marked.chars().any(|c| code_of(c).is_some()) {
			continue;
		}
		let clean = liberl_tool::liberl::compare::clean(&marked, true);
		let chars: Vec<char> = clean.chars().collect();
		for (i, &c) in chars.iter().enumerate() {
			if let Some(n) = code_of(c) {
				let e = m.entry(n).or_insert((0, String::new()));
				e.0 += 1;
				if e.1.is_empty() {
					let a = i.saturating_sub(40);
					let b = (i + 40).min(chars.len());
					let s: String = chars[a..b].iter().map(|&c| if code_of(c) == Some(n) && c == chars[i] { '▮' } else if code_of(c).is_some() { '◦' } else if c == '\n' { ' ' } else { c }).collect();
					e.1 = format!("{}{}{}", if a > 0 { "…" } else { "" }, s.trim(), if b < chars.len() { "…" } else { "" });
				}
			}
		}
	}
	m
}

pub fn sky_devices() -> [&'static str; 6] {
	["PlayStation", "Xbox", "Nintendo Switch", "Steam Deck", "PlayStation 4", tr("Клавиатура", "Keyboard")]
}

pub(crate) const SKY_SET_ROW: [u32; 5] = [6, 9, 0, 12, 3];

pub(crate) fn sky_pad_cell(key: &str) -> Option<(u32, u32, u32)> {
	Some(match key {
		"east" => (0, 0, 1),
		"south" => (0, 1, 1),
		"north" => (0, 2, 1),
		"west" => (0, 3, 1),
		"L1" => (0, 4, 2),
		"R1" => (0, 6, 2),
		"view" => (0, 8, 2),
		"LS" => (1, 0, 1),
		"RS" => (1, 1, 1),
		"L3" => (1, 2, 1),
		"R3" => (1, 3, 1),
		"L2" => (1, 4, 2),
		"R2" => (1, 6, 2),
		"up" => (1, 8, 1),
		"down" => (1, 9, 1),
		"left" => (1, 10, 1),
		"right" => (1, 11, 1),
		"dpadUD" => (1, 12, 1),
		"dpadLR" => (1, 13, 1),
		"menu" => (1, 15, 1),
		"dpad" => (2, 12, 1),
		_ => return None,
	})
}

pub(crate) fn keys_sky() -> Vec<(String, u32, u32)> {
	let mut v = Vec::new();
	let mut row = |r: u32, names: &[&str]| {
		for (i, n) in names.iter().enumerate() {
			if !n.is_empty() {
				v.push((n.to_string(), r, i as u32));
			}
		}
	};
	row(15, &["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"]);
	row(16, &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]);
	row(17, &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"]);
	row(18, &["A", "S", "D", "F", "G", "H", "J", "K", "L"]);
	row(19, &["Z", "X", "C", "V", "B", "N", "M", "Space"]);
	row(20, &["`", "-", "=", "[", "]", "\\", ";", "'", ",", ".", "/", "<"]);
	row(21, &["Shift", "Shift R", "Ctrl", "Ctrl R", "Alt", "Alt R", "Esc", "Enter", "Backspace", "Tab", "Caps Lock", "PrtScr"]);
	row(22, &["←", "→", "↑", "↓", "Ins", "Del", "Home", "End", "Page Up", "Page Down", "", tr("Стрелки", "Arrows")]);
	row(23, &["Num 1", "Num 2", "Num 3", "Num 4", "Num 5", "Num 6", "Num 7", "Num 8", "Num 9", "Num 0"]);
	row(24, &["Num +", "Num -", "Num *", "Num /", "Num Enter", "Num .", "Num Lock"]);
	row(26, &[tr("Мышь Л", "Mouse L"), tr("Мышь П", "Mouse R"), tr("Колесо", "Wheel"), tr("Мышь 4", "Mouse 4"), tr("Мышь 5", "Mouse 5"), tr("Колесо ↕", "Wheel ↕"), tr("Колесо ↑", "Wheel ↑"), tr("Колесо ↓", "Wheel ↓")]);
	row(27, &[tr("Мышь", "Mouse"), tr("Мышь ↕", "Mouse ↕"), tr("Мышь ↔", "Mouse ↔"), tr("Мышь ↕↔", "Mouse ↕↔")]);
	v
}

pub(crate) fn default_pad_sky(n: u32) -> Option<&'static str> {
	Some(match n {
		900 | 1516 => "south",
		901 | 1517 => "east",
		902 => "south",
		903 => "east",
		904 => "north",
		905 => "R2",
		906 => "L1",
		907 => "L2",
		908 => "west",
		913 => "R3",
		914 => "L3",
		1542 => "south",
		916 => "up",
		917 => "down",
		918 => "left",
		919 => "right",
		1021 | 1500..=1503 => "LS",
		1022 | 1504..=1507 | 1600 | 1601 => "RS",
		1508 => "up",
		1509 => "down",
		1510 => "right",
		1511 => "left",
		1512 => "R1",
		1513 => "L1",
		1514 | 1529 | 1536 | 1546 | 1555 | 1556 => "menu",
		1570 => "down",
		1563 => "R1",
		1564 => "L1",
		1515 | 1544 => "view",
		1537 | 1535 | 1545 => "R1",
		1543 => "L1",
		1569 | 1530 | 1559 => "L2",
		1568 | 1524 | 1558 => "R2",
		1561 => "L3",
		1525 => "up",
		1526 => "down",
		1527 => "left",
		1528 => "right",
		1532 | 1533 => "north",
		1531 => "west",
		1547 | 1549 => "east",
		1534 | 1548 => "south",
		1550 => "east",
		1551 => "north",
		1552 => "west",
		1541 => "east",
		1540 => "south",
		1538 => "north",
		1539 => "west",
		1553 => "north",
		1554 => "west",
		1602 => "north",
		1603 => "south",
		1604 => "west",
		1605 => "east",
		_ => return None,
	})
}

pub(crate) fn action_name_sky(n: u32) -> Option<&'static str> {
	Some(match n {
		900 => tr("подтвердить / говорить / осмотреть", "confirm / talk / examine"),
		901 => tr("отмена", "cancel"),
		902 => tr("атака", "attack"),
		903 => tr("уворот", "dodge"),
		904 => tr("атака ремеслом", "craft attack"),
		905 => "Combo Attack (1st) / Brave Rush (2nd)",
		906 => tr("рывок", "dash"),
		907 => tr("сменить лидера", "change leader"),
		908 => tr("сменить тактику", "change tactics"),
		913 => tr("сбросить камеру", "reset camera"),
		914 => tr("захват цели", "target lock"),
		916 => tr("журнал", "log"),
		917 => tr("карта", "map"),
		918 => tr("быстрый доступ: предметы", "quick access: items"),
		919 => tr("быстрый доступ: искусства", "quick access: arts"),
		1021 => tr("движение", "movement"),
		1022 => tr("камера / смена цели", "camera / change target"),
		1500 => tr("движение вперёд", "move forward"),
		1501 => tr("движение назад", "move back"),
		1502 => tr("движение вправо", "move right"),
		1503 => tr("движение влево", "move left"),
		1504 => tr("камера вверх", "camera up"),
		1505 => tr("камера вниз", "camera down"),
		1506 => tr("камера вправо", "camera right"),
		1507 => tr("камера влево", "camera left"),
		1508 => tr("меню: вверх", "menu: up"),
		1509 => tr("меню: вниз", "menu: down"),
		1510 => tr("меню: вправо", "menu: right"),
		1511 => tr("меню: влево", "menu: left"),
		1512 => tr("следующая вкладка", "next tab"),
		1513 => tr("предыдущая вкладка", "previous tab"),
		1514 => tr("главное меню", "main menu"),
		1515 => tr("справка", "help"),
		1516 => tr("подтвердить", "confirm"),
		1517 => tr("отмена", "cancel"),
		1518 => tr("следующая цель", "next target"),
		1519 => tr("предыдущая цель", "previous target"),
		1520 => tr("следующая команда", "next command"),
		1521 => tr("предыдущая команда", "previous command"),
		1522 => tr("следующая цель команды", "next command target"),
		1523 => tr("предыдущая цель команды", "previous command target"),
		1524 => "S-Break",
		1525 => "S-Break ↑",
		1526 => "S-Break ↓",
		1527 => "S-Break ←",
		1528 => "S-Break →",
		1529 => tr("сведения о враге / пропуск анимации (2nd)", "enemy info / skip animation (2nd)"),
		1530 => tr("доп. сведения", "more info"),
		1531 => tr("бой: искусства", "battle: arts"),
		1532 => tr("бой: ремесло", "battle: crafts"),
		1533 => tr("бой: предметы", "battle: items"),
		1534 => tr("бой: Overdrive (удерживать)", "battle: Overdrive (hold)"),
		1535 => tr("бой: смена меню", "battle: switch menu"),
		1536 => tr("подробности / пропуск анимации", "details / skip animation"),
		1537 => tr("блокноты (удерживать)", "notebooks (hold)"),
		1538 => tr("блокнот: бой", "notebook: battle"),
		1539 => tr("блокнот: рецепты", "notebook: recipes"),
		1540 => tr("блокнот: книги", "notebook: books"),
		1541 => tr("блокнот: главный (задания)", "notebook: main (quests)"),
		1542 => tr("взаимодействие / магазин", "interact / shop"),
		1543 => tr("ускоренный режим", "high-speed mode"),
		1544 => tr("автопрокрутка текста", "auto-advance text"),
		1545 => tr("скрыть окно текста", "hide the text window"),
		1546 => tr("пропуск сцены / пауза", "skip scene / pause"),
		1547 => tr("бой: обычная атака", "battle: normal attack"),
		1548 => tr("бой: отступление (удерживать)", "battle: escape (hold)"),
		1549 => tr("бой: защита", "battle: guard"),
		1550 => tr("Brave: Chase (добивание)", "Brave: Chase (finisher)"),
		1551 => tr("Brave: Rush (связка)", "Brave: Rush (combo)"),
		1552 => "Brave: Burst",
		1553 => tr("действие меню 1", "menu action 1"),
		1554 => tr("действие меню 2", "menu action 2"),
		1555 => tr("действие меню 3", "menu action 3"),
		1556 => tr("действие меню 4 (2nd: сменить обложку орбмента)", "menu action 4 (2nd: change the orbment cover)"),
		1557 => tr("шаг", "walk"),
		1558 => tr("приблизить", "zoom in"),
		1559 => tr("отдалить", "zoom out"),
		1560 => tr("линия связи", "link line"),
		1561 => tr("карта: к своему месту", "map: to your position"),
		1562 => tr("сбросить вид", "reset view"),
		1563 => tr("приблизить (2)", "zoom in (2)"),
		1564 => tr("отдалить (2)", "zoom out (2)"),
		1565 => tr("карта: этаж выше", "map: floor up"),
		1566 => tr("карта: этаж ниже", "map: floor down"),
		1567 => tr("следующая реплика", "next line"),
		1568 => tr("скрыть интерфейс", "hide the interface"),
		1569 => tr("вид от первого лица", "first-person view"),
		1570 => tr("блокнот: рыбалка (2nd)", "notebook: fishing (2nd)"),
		1571 => tr("просмотр: камера вперёд", "viewer: camera forward"),
		1572 => tr("просмотр: камера назад", "viewer: camera back"),
		1573 => tr("просмотр: камера влево", "viewer: camera left"),
		1574 => tr("просмотр: камера вправо", "viewer: camera right"),
		1575 => tr("просмотр: наклон влево", "viewer: tilt left"),
		1576 => tr("просмотр: наклон вправо", "viewer: tilt right"),
		1577 => tr("просмотр: сброс наклона", "viewer: reset tilt"),
		1578 => tr("просмотр: камера выше", "viewer: camera higher"),
		1579 => tr("просмотр: камера ниже", "viewer: camera lower"),
		1580 => tr("просмотр: повернуть персонажа влево", "viewer: turn the character left"),
		1581 => tr("просмотр: повернуть персонажа вправо", "viewer: turn the character right"),
		1606 => tr("рыбалка: стик или →", "fishing: stick or →"),
		1607 => tr("рыбалка: стик или ←", "fishing: stick or ←"),
		1608 => tr("слоты: стик или ↓", "slots: stick or ↓"),
		1600 => tr("правый стик / мышь", "right stick / mouse"),
		1601 => tr("правый стик / колесо мыши", "right stick / mouse wheel"),
		1602 => tr("кольцо команд: верх", "command ring: top"),
		1603 => tr("кольцо команд: низ", "command ring: bottom"),
		1604 => tr("кольцо команд: лево", "command ring: left"),
		1605 => tr("кольцо команд: право", "command ring: right"),
		_ => return None,
	})
}

pub const SKY_GAMES: [(&str, &str); 2] = [("Sky 1st", "Sky-1"), ("Sky 2nd", "Sky-2")];

type Located = (String, Vec<(u32, u32, u32, u32)>, u8);
