use std::mem::{size_of_val, transmute};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::text::LayoutJob;
use eframe::egui::*;
use eframe::{App, CreationContext, NativeOptions};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::Value;
use windows::core::{s, w, HSTRING};
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;

const DARK: Color32 = Color32::from_rgb(0x68, 0x34, 0xAC);
const LIGHT: Color32 = Color32::from_rgb(0x88, 0x40, 0xDC);
const WIDTH: f32 = 500.0;
const HEIGHT: f32 = 250.0;
const EDGE: f32 = 32.0;

#[derive(Clone, Default)]
pub struct Status(Arc<Mutex<Screen>>);

#[derive(Clone, Default)]
struct Screen {
	text: String,
	progress: Option<f32>,
	error: Option<String>,
	done: bool,
}

struct Window {
	status: Status,
	opened: Instant,
	mark: TextureHandle,
	progress: f32,
}



pub fn show(title: &str, work: impl FnOnce(&Status) -> Result<()> + Send + 'static) -> Result<()>
{
	unsafe { SetCurrentProcessExplicitAppUserModelID(w!("Octane.Launcher"))? };

	let status = Status::default();
	let worker = thread::spawn({
		let status = status.clone();
		move || status.finish(work(&status))
	});

	let icon = image::load_from_memory(include_bytes!("../icon.png"))?.to_rgba8();
	let icon = IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() };
	let viewport = ViewportBuilder::default()
		.with_title(title)
		.with_icon(icon)
		.with_inner_size([WIDTH, HEIGHT])
		.with_resizable(false)
		.with_decorations(false)
		.with_transparent(true);
	let options = NativeOptions { viewport, centered: true, ..Default::default() };
	let opened = eframe::run_native(title, options, Box::new(|cc| {
		Ok(Box::new(Window::new(cc, status.clone())))
	}));
	if opened.is_ok() {
		return Ok(());
	}

	worker.join().unwrap();
	if let Some(error) = status.screen().error {
		unsafe { MessageBoxW(None, &HSTRING::from(error), &HSTRING::from(title), MB_ICONERROR) };
	}
	Ok(())
}



impl Status {
	pub fn text(&self, key: &str, name: &str)
	{
		let mut locale = [0; 85];
		unsafe { GetUserDefaultLocaleName(&mut locale) };
		let language = String::from_utf16_lossy(&locale[..2]);
		let texts: Value = serde_json::from_str(include_str!("../texts.json")).unwrap();
		let text = texts[&language][key].as_str().or(texts["en"][key].as_str()).unwrap();

		let mut screen = self.0.lock().unwrap();
		screen.text = text.replace("{product}", name);
		screen.progress = None;
	}



	pub fn progress(&self, progress: f32)
	{
		self.0.lock().unwrap().progress = Some(progress);
	}



	fn finish(&self, result: Result<()>)
	{
		let mut screen = self.0.lock().unwrap();
		match result {
			Ok(()) => screen.done = true,
			Err(error) => screen.error = Some(format!("{error:#}")),
		}
	}



	fn screen(&self) -> Screen
	{
		self.0.lock().unwrap().clone()
	}
}



impl Window {
	fn new(cc: &CreationContext, status: Status) -> Window
	{
		let mut fonts = FontDefinitions::default();
		let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default());
		for file in ["segoeui.ttf", "SegUIVar.ttf"] {
			if let Ok(font) = std::fs::read(windows.join("Fonts").join(file)) {
				fonts.font_data.insert(file.into(), FontData::from_owned(font));
				fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, file.into());
			}
		}
		cc.egui_ctx.set_fonts(fonts);
		make_glass(cc);

		let mut mark = image::load_from_memory(include_bytes!("../mark.png")).unwrap().to_rgba8();
		for pixel in mark.pixels_mut() {
			let alpha = pixel.0[3] as u16;
			for color in &mut pixel.0[..3] {
				*color = (*color as u16 * alpha / 255) as u8;
			}
		}
		let size = [mark.width() as usize, mark.height() as usize];
		let mark = ColorImage::from_rgba_premultiplied(size, &mark);
		let mark = cc.egui_ctx.load_texture("mark", mark, TextureOptions::LINEAR);
		Window { status, opened: Instant::now(), mark, progress: 0.0 }
	}



	fn draw(&mut self, ui: &mut Ui)
	{
		let window = ui.max_rect();
		let glass = Color32::from_rgba_premultiplied(8, 8, 9, 110);
		ui.painter().rect_filled(window, 0.0, glass);
		if ui.interact(window, Id::new("drag"), Sense::drag()).drag_started() {
			ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
		}

		let size = vec2(84.0 * self.mark.aspect_ratio(), 84.0);
		let mark = Rect::from_center_size(pos2(WIDTH / 2.0, 88.0), size);
		Image::new(&self.mark).paint_at(ui, mark);

		let screen = self.status.screen();
		if let Some(error) = &screen.error {
			draw_text(ui, error, 15.0);
		} else {
			draw_text(ui, &screen.text, 18.0);
			self.draw_bar(ui, screen.progress);
		}
		draw_close(ui);
	}



	fn draw_bar(&mut self, ui: &Ui, progress: Option<f32>)
	{
		let bar = Rect::from_min_max(pos2(EDGE, 204.0), pos2(WIDTH - EDGE, 208.0));
		ui.painter().rect_filled(bar, 2.0, white(36));

		let mut from = 0.0;
		let mut to = self.progress;
		if let Some(progress) = progress {
			self.progress += (progress - self.progress) * 0.16;
		} else {
			let time = (self.opened.elapsed().as_secs_f32() / 1.5).fract();
			let slide = time * time * (3.0 - 2.0 * time);
			from = slide * 1.36 - 0.36;
			to = from + 0.36;
		}

		let left = lerp(bar.left()..=bar.right(), from.max(0.0));
		let right = lerp(bar.left()..=bar.right(), to.min(1.0)).max(left);
		let mut fill = Mesh::default();
		fill.colored_vertex(pos2(left, bar.top()), DARK);
		fill.colored_vertex(pos2(left, bar.bottom()), DARK);
		fill.colored_vertex(pos2(right, bar.top()), LIGHT);
		fill.colored_vertex(pos2(right, bar.bottom()), LIGHT);
		fill.add_triangle(0, 1, 2);
		fill.add_triangle(1, 2, 3);
		ui.painter().add(fill);
	}
}



impl App for Window {
	fn clear_color(&self, _visuals: &Visuals) -> [f32; 4]
	{
		[0.0; 4]
	}



	fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame)
	{
		hide_buttons(frame);
		ctx.request_repaint_after(Duration::from_millis(16));
		if self.status.screen().done {
			ctx.send_viewport_cmd(ViewportCommand::Close);
			return;
		}
		CentralPanel::default().frame(Frame::none()).show(ctx, |ui| self.draw(ui));
	}
}



fn white(alpha: u8) -> Color32
{
	Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}



fn draw_text(ui: &Ui, text: &str, size: f32)
{
	let font = FontId::proportional(size);
	let mut job = LayoutJob::simple(text.into(), font, Color32::WHITE, WIDTH - EDGE * 2.0);
	job.halign = Align::Center;
	job.wrap.max_rows = 3;

	let text = ui.painter().layout_job(job);
	ui.painter().galley(pos2(WIDTH / 2.0, 194.0 - text.size().y), text, Color32::WHITE);
}



fn draw_close(ui: &Ui)
{
	let button = Rect::from_min_size(pos2(WIDTH - 40.0, 12.0), vec2(28.0, 28.0));
	let response = ui.interact(button, Id::new("close"), Sense::click());
	let plate = if response.hovered() { 51 } else { 26 };
	ui.painter().rect_filled(button, 5.0, white(plate));

	let cross = button.shrink(9.0);
	let stroke = Stroke::new(1.6_f32, white(204));
	ui.painter().line_segment([cross.left_top(), cross.right_bottom()], stroke);
	ui.painter().line_segment([cross.right_top(), cross.left_bottom()], stroke);
	if response.clicked() {
		ui.ctx().send_viewport_cmd(ViewportCommand::Close);
	}
}



fn hwnd(window: &impl HasWindowHandle) -> Option<HWND>
{
	match window.window_handle().ok()?.as_raw() {
		RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get())),
		_ => None,
	}
}



fn hide_buttons(window: &impl HasWindowHandle)
{
	let Some(hwnd) = hwnd(window) else { return };
	unsafe {
		let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
		let menu = WS_SYSMENU.0 as isize;
		if style & menu != 0 {
			SetWindowLongPtrW(hwnd, GWL_STYLE, style & !menu);
			SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE).ok();
		}
	}
}



fn make_glass(cc: &CreationContext)
{
	let Some(hwnd) = hwnd(cc) else { return };

	unsafe {
		let all = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
		DwmExtendFrameIntoClientArea(hwnd, &all).ok();
		let round = &DWMWCP_ROUND as *const _ as _;
		DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, round, 4).ok();
		let none = &DWMWA_COLOR_NONE as *const _ as _;
		DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, none, 4).ok();

		let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return };
		let Some(set) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return };
		let set: extern "system" fn(HWND, &[usize; 3]) -> i32 = transmute(set);
		let acrylic: [u32; 4] = [4, 0, 0x01000000, 0];
		set(hwnd, &[19, acrylic.as_ptr() as usize, size_of_val(&acrylic)]);
	}
}
