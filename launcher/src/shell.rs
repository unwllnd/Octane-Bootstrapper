use std::mem::ManuallyDrop;
use std::path::PathBuf;

use anyhow::Result;
use windows::core::{ComInterface, HSTRING, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use crate::update::{launcher, VERSION};

pub const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Octane";

pub struct App {
	pub name: &'static str,
	pub link: &'static str,
	pub arg: &'static str,
	pub icon: i32,
}

pub const PLAYER: App = App { name: "Octane", link: "octane-player", arg: "", icon: 1 };
pub const STUDIO: App = App { name: "Octane Studio", link: "octane-studio", arg: "--studio", icon: 2 };



pub fn register() -> Result<()>
{
	let exe = launcher().display().to_string();
	let user = RegKey::predef(HKEY_CURRENT_USER);
	for app in [PLAYER, STUDIO] {
		let (link, _) = user.create_subkey(format!(r"Software\Classes\{}", app.link))?;
		link.set_value("", &format!("URL:{}", app.name))?;
		link.set_value("URL Protocol", &"")?;
		link.create_subkey("DefaultIcon")?.0.set_value("", &format!("{exe},-{}", app.icon))?;
		link.create_subkey(r"shell\open\command")?.0.set_value("", &format!("\"{exe}\" \"%1\""))?;

		if crate::load_state(app.link).is_none() {
			save_shortcuts(&app)?;
			crate::save_state(app.link, "")?;
		}
	}

	let (entry, _) = user.create_subkey(UNINSTALL)?;
	entry.set_value("DisplayName", &"Octane")?;
	entry.set_value("DisplayIcon", &exe)?;
	entry.set_value("DisplayVersion", &VERSION)?;
	entry.set_value("Publisher", &"Octane")?;
	entry.set_value("UninstallString", &format!("\"{exe}\" --uninstall"))?;
	Ok(())
}



pub fn shortcuts(app: &App) -> Result<[PathBuf; 2]>
{
	let file = format!("{}.lnk", app.name);
	let folders = [&FOLDERID_Programs, &FOLDERID_Desktop];
	let [menu, desktop] = folders.map(|id| unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) });
	let (menu, desktop) = unsafe { (menu?.to_string()?, desktop?.to_string()?) };
	Ok([PathBuf::from(menu).join(&file), PathBuf::from(desktop).join(&file)])
}



pub fn set_taskbar(window: HWND, app: &App) -> Result<()>
{
	let exe = launcher().display().to_string();
	let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(window)? };
	set(&store, &PKEY_AppUserModel_RelaunchCommand, &format!("\"{exe}\" {}", app.arg))?;
	set(&store, &PKEY_AppUserModel_RelaunchIconResource, &format!("{exe},-{}", app.icon))?;
	set(&store, &PKEY_AppUserModel_RelaunchDisplayNameResource, app.name)?;
	set(&store, &PKEY_AppUserModel_ID, app.link)
}



fn save_shortcuts(app: &App) -> Result<()>
{
	unsafe {
		CoInitializeEx(None, COINIT_APARTMENTTHREADED)?;
		let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
		let exe = HSTRING::from(launcher().as_path());
		link.SetPath(&exe)?;
		link.SetArguments(&HSTRING::from(app.arg))?;
		link.SetIconLocation(&exe, -app.icon)?;
		set(&link.cast()?, &PKEY_AppUserModel_ID, app.link)?;
		for path in shortcuts(app)? {
			link.cast::<IPersistFile>()?.Save(&HSTRING::from(path.as_path()), true)?;
		}
	}
	Ok(())
}



fn set(store: &IPropertyStore, key: &PROPERTYKEY, text: &str) -> Result<()>
{
	let text = HSTRING::from(text);
	let mut value = PROPVARIANT_0_0 { vt: VT_LPWSTR, ..Default::default() };
	value.Anonymous = PROPVARIANT_0_0_0 { pwszVal: PWSTR(text.as_ptr() as *mut u16) };
	let value = PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: ManuallyDrop::new(value) } };
	unsafe {
		store.SetValue(key, &value)?;
		store.Commit()?;
	}
	Ok(())
}
