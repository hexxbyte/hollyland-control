#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod a1;
mod config;
mod device;
mod hotkey;
mod level;
mod protocol;
mod speech;

use config::Config;
use device::{Command, Device, Snapshot};
use hotkey::Hotkey;
use speech::Speech;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use wx_utils::shortcuts::prompt_for_shortcuts;
use wx_utils::tray::{Tray, Visibility};
use wxdragon::prelude::*;
use wxdragon::timer::Timer;

static HOTKEY_PRESSED: AtomicBool = AtomicBool::new(false);
static EXIT_PICKED: AtomicBool = AtomicBool::new(false);

const M2_NOISE: [&str; 3] = ["Off", "Weak", "Strong"];
const A1_NOISE: [&str; 4] = ["Off", "Weak", "Medium", "Strong"];
const VOLUME: [&str; 6] = ["1 (quietest)", "2", "3", "4", "5", "6 (loudest)"];
const OFF_ON: [&str; 2] = ["Off", "On"];

fn battery_text(s: &Snapshot) -> String {
    let Some(hb) = s.heartbeat.filter(|_| s.connected) else {
        return match &s.problem {
            Some(problem) => format!("Receiver problem: {problem}"),
            None => "Receiver not connected".into(),
        };
    };
    let mic = |i: usize| match hb.mics[i] {
        Some(battery) => format!("Mic {}: {battery}%", i + 1),
        None => format!("Mic {}: not connected", i + 1),
    };
    format!("{}\n{}", mic(0), mic(1))
}

fn device_info(s: &Snapshot) -> String {
    let mut text = String::new();
    for (name, unit) in ["Receiver", "Mic 1", "Mic 2"].iter().zip(&s.units) {
        let version = unit.version.as_deref().unwrap_or("not connected");
        let serial = unit.serial.as_deref().unwrap_or("unknown");
        text += &format!("{name}: firmware {version}, serial number {serial}.\r\n");
    }
    text
}

/// A label followed by a combo box. Creation order gives the screen reader name.
fn labelled_choice(
    panel: &Panel,
    sizer: &BoxSizer,
    label: &str,
    items: &[&str],
) -> (StaticText, Choice) {
    let text = StaticText::builder(panel).with_label(label).build();
    let choice = Choice::builder(panel).build();
    for item in items {
        choice.append(item);
    }
    choice.enable(false);
    sizer.add(
        &text,
        0,
        SizerFlag::Left | SizerFlag::Right | SizerFlag::Top,
        8,
    );
    sizer.add(
        &choice,
        0,
        SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right,
        8,
    );
    (text, choice)
}

fn button(panel: &Panel, sizer: &BoxSizer, label: &str) -> Button {
    let button = Button::builder(panel).with_label(label).build();
    sizer.add(
        &button,
        0,
        SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Top,
        8,
    );
    button
}

fn show_text(parent: &Frame, title: &str, text: &str) {
    let dialog = Dialog::builder(parent, title).with_size(520, 260).build();
    let panel = Panel::builder(&dialog).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let label = StaticText::builder(&panel).with_label(title).build();
    let field = TextCtrl::builder(&panel)
        .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly)
        .build();
    field.set_value(text);
    let close = Button::builder(&panel)
        .with_id(ID_CANCEL)
        .with_label("Close")
        .build();
    close.on_click(move |_| dialog.end_modal(ID_CANCEL));
    sizer.add(&label, 0, SizerFlag::All, 8);
    sizer.add(
        &field,
        1,
        SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right,
        8,
    );
    sizer.add(&close, 0, SizerFlag::All, 8);
    panel.set_sizer(sizer, true);
    let outer = BoxSizer::builder(Orientation::Vertical).build();
    outer.add(&panel, 1, SizerFlag::Expand, 0);
    dialog.set_sizer(outer, true);
    dialog.layout();
    field.set_focus();
    dialog.show_modal();
    dialog.destroy();
}

/// The settings file and the hotkey it holds.
struct Settings {
    /// None if the program's own path is unknown.
    file: Option<std::path::PathBuf>,
    config: Config,
    hotkey: Hotkey,
}

impl Settings {
    /// Also returns why the defaults are in use, if the file could not be used.
    fn load() -> (Self, Option<String>) {
        let file = config::path().ok();
        let loaded = match &file {
            Some(f) => Config::load(f),
            None => Err("the program's folder is unknown".into()),
        };
        let (config, problem) = match loaded {
            Ok(config) => (config, None),
            Err(e) => (
                Config::default(),
                Some(format!("Could not use the settings file: {e}.")),
            ),
        };
        let (hotkey, hotkey_problem) =
            Hotkey::new(&config, || HOTKEY_PRESSED.store(true, Ordering::Relaxed));
        (
            Settings {
                file,
                config,
                hotkey,
            },
            problem.or(hotkey_problem),
        )
    }

    fn save(&mut self) -> std::io::Result<()> {
        self.config.hotkey = self.hotkey.saved_form();
        let file = self
            .file
            .as_ref()
            .ok_or_else(|| std::io::Error::other("no settings file"))?;
        self.config.save(file)
    }

    /// Shows the shortcuts dialog. Returns what to announce, if anything changed.
    fn edit_hotkey(&mut self, parent: &Frame) -> Option<String> {
        // While registered, Windows would keep the hotkey from the dialog's key field.
        self.hotkey.unregister();
        let old = self.hotkey.shortcuts.clone();
        let Some(new) = prompt_for_shortcuts(parent, &old).filter(|new| new.0 != old.0) else {
            return self.hotkey.register().err();
        };
        self.hotkey.shortcuts = new;
        if let Err(e) = self.hotkey.register() {
            self.hotkey.shortcuts = old;
            return Some(match self.hotkey.register() {
                Ok(()) => format!("{e} The hotkey is unchanged."),
                Err(again) => format!("{e} {again}"),
            });
        }
        Some(match self.save() {
            Err(e) => format!("Hotkey changed, but not saved: {e}"),
            Ok(()) => match &self.hotkey.shortcuts.0 {
                Some(chord) => format!("Hotkey set to {}.", chord.to_display_string()),
                None => "Hotkey cleared.".into(),
            },
        })
    }
}

fn build() {
    let frame = Frame::builder()
        .with_title("Hollyland Control")
        .with_size(Size::new(460, 640))
        .build();
    let panel = Panel::builder(&frame).build();
    let columns = BoxSizer::builder(Orientation::Horizontal).build();
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    // The A1's own settings go in a second column.
    let extra_sizer = BoxSizer::builder(Orientation::Vertical).build();

    let battery = TextCtrl::builder(&panel)
        .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly)
        .with_size(Size::new(-1, 60))
        .build();
    battery.set_name("Battery status");
    battery.set_value("Looking for the receiver");
    sizer.add(&battery, 0, SizerFlag::Expand | SizerFlag::All, 8);

    let (_, noise) = labelled_choice(&panel, &sizer, "Noise cancellation", &M2_NOISE);
    let (_, volume) = labelled_choice(&panel, &sizer, "Mic volume", &VOLUME);
    let (lock_label, lock) = labelled_choice(&panel, &sizer, "Volume lock", &OFF_ON);
    let extras: Vec<(a1::Control, StaticText, Choice)> = a1::EXTRAS
        .iter()
        .map(|&(control, label, items)| {
            let (text, choice) = labelled_choice(&panel, &extra_sizer, label, items);
            (control, text, choice)
        })
        .collect();
    for (_, text, choice) in &extras {
        text.show(false);
        choice.show(false);
    }
    let level_button = button(&panel, &sizer, "Check microphone level");
    let info = button(&panel, &sizer, "Device information");
    let hotkeys_button = button(&panel, &sizer, "Hotkeys");
    let status_label = StaticText::builder(&panel)
        .with_label("Last message")
        .build();
    let status = TextCtrl::builder(&panel)
        .with_style(TextCtrlStyle::ReadOnly)
        .build();
    sizer.add(
        &status_label,
        0,
        SizerFlag::Left | SizerFlag::Right | SizerFlag::Top,
        8,
    );
    sizer.add(&status, 0, SizerFlag::Expand | SizerFlag::All, 8);

    lock_label.show(false);
    lock.show(false);
    info.enable(false);
    columns.add_sizer(&sizer, 1, SizerFlag::Expand, 0);
    columns.add_sizer(&extra_sizer, 1, SizerFlag::Expand, 0);
    panel.set_sizer(columns, true);

    let device = Rc::new(Device::start());
    let speech = Rc::new(RefCell::new(Speech::new()));
    // Text from background jobs, announced when it arrives.
    let (jobs, finished): (Sender<String>, Receiver<String>) = channel();

    // Show a message and speak it.
    let announce: Rc<dyn Fn(&str)> = {
        let speech = speech.clone();
        Rc::new(move |text: &str| {
            status.set_value(text);
            if let Err(e) = speech.borrow_mut().say(text) {
                status.set_value(&format!("{text} (Speech failed: {e})"));
            }
        })
    };
    let say_battery: Rc<dyn Fn()> = {
        let (device, announce) = (device.clone(), announce.clone());
        Rc::new(move || {
            let text = battery_text(&device.state.lock().unwrap());
            // One line reads better in speech and braille than two.
            announce(&text.replace('\n', ". ").replace('%', " percent"));
        })
    };

    let (mut loaded, problem) = Settings::load();
    if let Some(message) = loaded.hotkey.register().err().or(problem) {
        announce(&message);
    }
    let settings = Rc::new(RefCell::new(loaded));

    let d = device.clone();
    noise.on_selection_changed(move |_| {
        if let Some(i) = noise.get_selection() {
            let a1 = d.state.lock().unwrap().a1.is_some();
            d.send(match a1 {
                true => Command::A1(a1::Control::Noise, i as u8),
                false => Command::Noise(i as u8),
            });
        }
    });
    let d = device.clone();
    volume.on_selection_changed(move |_| {
        if let Some(i) = volume.get_selection() {
            let a1 = d.state.lock().unwrap().a1.is_some();
            d.send(match a1 {
                true => Command::A1(a1::Control::Volume, i as u8),
                false => Command::Volume(i as u8),
            });
        }
    });
    for &(control, _, choice) in &extras {
        let d = device.clone();
        choice.on_selection_changed(move |_| {
            if let Some(i) = choice.get_selection() {
                d.send(Command::A1(control, i as u8));
            }
        });
    }
    let d = device.clone();
    lock.on_selection_changed(move |_| {
        if let Some(i) = lock.get_selection() {
            d.send(Command::VoiceLock(i == 1));
        }
    });

    let (tx, say) = (jobs.clone(), announce.clone());
    level_button.on_click(move |_| {
        say("Listening for two seconds.");
        let tx = tx.clone();
        std::thread::spawn(move || {
            let text = level::measure().unwrap_or_else(|e| format!("Failed: {e:#}"));
            let _ = tx.send(text);
        });
    });

    let d = device.clone();
    info.on_click(move |_| {
        let text = device_info(&d.state.lock().unwrap());
        show_text(&frame, "Device information", &text);
    });

    let (s, say) = (settings.clone(), announce.clone());
    hotkeys_button.on_click(move |_| {
        let message = s.borrow_mut().edit_hotkey(&frame);
        if let Some(message) = message {
            say(&message);
        }
    });

    // Escape hides the window in the tray, where the icon brings it back.
    let visibility = Rc::new(Visibility::new(frame));
    let (click, show_hide) = (visibility.clone(), visibility.clone());
    let tray = Rc::new(
        Tray::builder("Hollyland Control")
            .on_click(move || click.come_forward())
            .on_show_hide(move || show_hide.show_or_hide())
            .build(&frame),
    );
    tray.hide();
    // Closing from inside the icon's own menu would destroy the icon under it.
    tray.on_exit(|| EXIT_PICKED.store(true, Ordering::Relaxed));
    let icon = tray.clone();
    frame.on_char_hook(move |event| {
        if let WindowEventData::Keyboard(key) = &event
            && key.get_key_code() == Some(WXK_ESCAPE)
        {
            icon.show();
            visibility.hide();
        } else {
            event.skip(true);
        }
    });

    // Copy the worker's state into the window.
    let timer = Rc::new(Timer::new(&frame));
    let mut shown = Shown::default();
    let d = device.clone();
    timer.on_tick(move |_| {
        if EXIT_PICKED.swap(false, Ordering::Relaxed) {
            frame.close(true);
            return;
        }
        // The icon is only there while the window is not.
        if frame.is_shown() {
            tray.hide();
        }
        if HOTKEY_PRESSED.swap(false, Ordering::Relaxed) {
            say_battery();
        }
        while let Ok(text) = finished.try_recv() {
            announce(&text);
        }
        let s = d.state.lock().unwrap().clone();

        let text = battery_text(&s);
        if battery.get_value() != text {
            battery.set_value(&text);
        }
        if s.error.0 != shown.error {
            shown.error = s.error.0;
            announce(&format!("Error: {}.", s.error.1));
            shown.values = Default::default();
            shown.extras = Default::default();
        }

        let is_a1 = s.a1.is_some();
        // Keep the last model's layout while nothing is connected.
        if s.connected && is_a1 != shown.a1 {
            shown.a1 = is_a1;
            noise.clear();
            let levels: &[&str] = if is_a1 { &A1_NOISE } else { &M2_NOISE };
            for level in levels {
                noise.append(level);
            }
            for (_, text, choice) in &extras {
                text.show(is_a1);
                choice.show(is_a1);
            }
            frame.set_size(Size::new(if is_a1 { 760 } else { 460 }, 640));
            panel.layout();
            shown.values = Default::default();
            shown.extras = Default::default();
        }

        let hb = s.heartbeat.filter(|_| s.connected);
        let mic_online = hb.is_some_and(|h| h.mics.iter().any(Option::is_some));
        noise.enable(mic_online && s.has_noise_switch);
        volume.enable(mic_online && !hb.is_some_and(|h| h.voice_lock));
        lock.enable(hb.is_some() && s.has_voice_lock);
        if lock.is_shown() != s.has_voice_lock {
            lock_label.show(s.has_voice_lock);
            lock.show(s.has_voice_lock);
            panel.layout();
        }
        info.enable(s.connected);

        let can_mute = s.units[0].version.as_deref().is_some_and(a1::can_mute);
        for (control, _, choice) in &extras {
            let online = |mic: usize| hb.is_some_and(|h| h.mics[mic].is_some());
            choice.enable(match control {
                a1::Control::Mute(mic) => can_mute && online(usize::from(*mic)),
                // As in the phone app, identification needs both mics.
                a1::Control::Identify => online(0) && online(1),
                _ => mic_online,
            });
        }

        // Only move a combo box when the receiver's value changes, or to confirm
        // it after all commands have finished, so typing is never undone midway.
        if s.done != shown.done && s.done == d.sent() {
            shown.done = s.done;
            shown.values = Default::default();
            shown.extras = Default::default();
        }
        let values = hb.map_or([None; 3], |h| {
            [Some(h.noise), Some(h.volume), Some(u8::from(h.voice_lock))]
        });
        if s.done == d.sent() {
            for ((choice, value), old) in [noise, volume, lock]
                .iter()
                .zip(values)
                .zip(&mut shown.values)
            {
                if let Some(v) = value
                    && *old != value
                {
                    choice.set_selection(u32::from(v));
                    *old = value;
                }
            }
            if let Some(status) = s.a1.as_deref().filter(|_| s.connected) {
                for ((control, _, choice), old) in extras.iter().zip(&mut shown.extras) {
                    let value = Some(a1::value(status, *control));
                    if *old != value {
                        choice.set_selection(u32::from(a1::value(status, *control)));
                        *old = value;
                    }
                }
            }
        }
    });
    timer.start(100, false);

    let keep = timer.clone();
    frame.on_close(move |event| {
        keep.stop();
        settings.borrow_mut().hotkey.unregister();
        event.skip(true);
    });

    frame.show(true);
    frame.centre();
    battery.set_focus();
}

#[derive(Default)]
struct Shown {
    values: [Option<u8>; 3],
    extras: [Option<u8>; a1::EXTRAS.len()],
    a1: bool,
    done: u64,
    error: u64,
}

fn main() {
    let _ = wxdragon::main(|_| build());
}
