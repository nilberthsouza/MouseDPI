//! MouseDPI: ícone na bandeja que mostra e ajusta o DPI efetivo do mouse.
#![windows_subsystem = "windows"]

mod mouse;

use mouse::Mouse;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, SetTimer, TranslateMessage, MSG,
};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const PRESETS: [u32; 10] = [200, 400, 600, 800, 1000, 1200, 1400, 1600, 1800, 2000];
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_NAME: &str = "MouseDPI";

#[derive(Clone, Copy, PartialEq)]
struct State {
    dpi: Option<u32>,
    connected: bool,
}

fn settings_file() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    base.join(APP_NAME).join("dpi.txt")
}

fn load_dpi() -> Option<u32> {
    let text = std::fs::read_to_string(settings_file()).ok()?;
    text.trim().parse().ok().filter(|dpi| PRESETS.contains(dpi))
}

fn save_dpi(dpi: u32) {
    let path = settings_file();
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(path, dpi.to_string());
}

/// Thread que fala com o mouse. O mouse esquece a escala quando é desligado,
/// então a escolha salva é reaplicada sempre que ele volta.
fn worker(commands: Receiver<u32>, states: Sender<State>) {
    let mut wanted = load_dpi();
    let mut device: Option<Mouse> = None;
    let mut state = State { dpi: wanted, connected: false };
    loop {
        if device.is_none() {
            device = Mouse::find();
        }
        let mut current = device.as_ref().and_then(Mouse::dpi);
        if let (Some(mouse), Some(now), Some(target)) = (&device, current, wanted) {
            if now != target && mouse.set_dpi(target).is_some() {
                current = mouse.dpi();
            }
        }
        // Sem resposta: reabre na próxima volta (receptor pode ter sido trocado).
        if current.is_none() {
            device = None;
        }
        state = State { dpi: current.or(wanted).or(state.dpi), connected: current.is_some() };
        if states.send(state).is_err() {
            return;
        }
        match commands.recv_timeout(Duration::from_secs(4)) {
            Ok(dpi) => {
                wanted = Some(dpi);
                save_dpi(dpi);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn autostart_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(APP_NAME))
        .is_ok()
}

fn set_autostart(enabled: bool) -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
    if enabled {
        let exe = std::env::current_exe()?;
        key.set_value(APP_NAME, &format!("\"{}\"", exe.display()))
    } else {
        key.delete_value(APP_NAME)
    }
}

/// Dígitos 3x5; cada linha usa os 3 bits baixos.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// Desenha o número do DPI no próprio ícone (32x32).
fn draw_icon(state: State) -> Icon {
    const SIZE: usize = 32;
    let background = if state.connected { [0, 110, 190, 255] } else { [90, 90, 90, 255] };
    let mut pixels: Vec<u8> = background.repeat(SIZE * SIZE);
    let text = state.dpi.map(|dpi| dpi.to_string()).unwrap_or_default();
    let width = (text.len() * 8).saturating_sub(2);
    let left = SIZE.saturating_sub(width) / 2;
    for (position, digit) in text.bytes().enumerate() {
        let rows = DIGITS[usize::from(digit - b'0')];
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..3 {
                if bits & (4 >> column) == 0 {
                    continue;
                }
                for y in 0..4 {
                    for x in 0..2 {
                        let px = left + position * 8 + column * 2 + x;
                        let py = 6 + row * 4 + y;
                        let at = (py * SIZE + px) * 4;
                        pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    Icon::from_rgba(pixels, SIZE as u32, SIZE as u32).expect("ícone 32x32")
}

fn describe(state: State) -> String {
    match (state.dpi, state.connected) {
        (Some(dpi), true) => format!("Mouse: {dpi} DPI"),
        (Some(dpi), false) => format!("Mouse: {dpi} DPI (dormindo ou desligado)"),
        (None, _) => "Mouse não encontrado (mexa o mouse)".to_string(),
    }
}

fn another_instance_running() -> bool {
    let name: Vec<u16> = "Local\\MouseDPI\0".encode_utf16().collect();
    // O handle fica aberto de propósito até o processo terminar.
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        handle.is_null() || GetLastError() == ERROR_ALREADY_EXISTS
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if another_instance_running() {
        return Ok(());
    }

    let menu = Menu::new();
    let header = MenuItem::new("Procurando o mouse…", false, None);
    menu.append(&header)?;
    menu.append(&PredefinedMenuItem::separator())?;
    let mut choices = Vec::new();
    for dpi in PRESETS {
        let note = if dpi == mouse::SENSOR_DPI { " (padrão)" } else { "" };
        let item = CheckMenuItem::new(format!("{dpi} DPI{note}"), true, false, None);
        menu.append(&item)?;
        choices.push((dpi, item));
    }
    menu.append(&PredefinedMenuItem::separator())?;
    let autostart = CheckMenuItem::new("Iniciar com o Windows", true, autostart_enabled(), None);
    menu.append(&autostart)?;
    let quit = MenuItem::new("Sair", true, None);
    menu.append(&quit)?;

    let mut shown = State { dpi: None, connected: false };
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(describe(shown))
        .with_icon(draw_icon(shown))
        .build()?;

    let (command_tx, command_rx) = mpsc::channel();
    let (state_tx, state_rx) = mpsc::channel();
    std::thread::spawn(move || worker(command_rx, state_tx));

    // O temporizador acorda o laço para ler as novidades da thread do mouse.
    unsafe { SetTimer(std::ptr::null_mut(), 0, 200, None) };
    let mut message: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == *quit.id() {
                return Ok(());
            }
            if event.id == *autostart.id() {
                let _ = set_autostart(autostart.is_checked());
                autostart.set_checked(autostart_enabled());
            }
            if let Some((dpi, _)) = choices.iter().find(|(_, item)| event.id == *item.id()) {
                command_tx.send(*dpi)?;
                // O clique alterna a marca; recoloca conforme o estado real.
                for (value, item) in &choices {
                    item.set_checked(value == dpi);
                }
            }
        }

        while let Ok(state) = state_rx.try_recv() {
            for (value, item) in &choices {
                item.set_checked(state.dpi == Some(*value));
            }
            if state != shown {
                shown = state;
                header.set_text(describe(state));
                tray.set_tooltip(Some(describe(state)))?;
                tray.set_icon(Some(draw_icon(state)))?;
            }
        }
    }
    Ok(())
}
