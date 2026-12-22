use eframe::egui;
use serde::{Deserialize, Serialize};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone)]
struct Vm {
    name: String,
    ram_mb: u32,
    disk_gb: u32,
    iso: PathBuf,
    dir: PathBuf,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// В параметрах QEMU запятая в пути экранируется удвоением.
fn esc(p: &Path) -> String {
    p.display().to_string().replace(',', ",,")
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn config() -> PathBuf {
    home().join(".config/qhel/vms.json")
}

impl Vm {
    fn disk(&self) -> PathBuf {
        self.dir.join("disk.qcow2")
    }

    fn socket(&self) -> PathBuf {
        let mut h = DefaultHasher::new();
        self.dir.hash(&mut h);
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("qhel-{:x}.sock", h.finish()))
    }

    fn running(&self) -> bool {
        UnixStream::connect(self.socket()).is_ok()
    }

    fn start(&self) -> Result<(), String> {
        if self.running() {
            return Ok(());
        }
        if !self.disk().exists() {
            return Err(format!("Нет диска: {}", self.disk().display()));
        }
        let log_path = self.dir.join("qemu.log");
        let log = std::fs::File::create(&log_path).map_err(text)?;
        let mut cmd = Command::new("qemu-system-x86_64");
        cmd.args(["-name", &self.name, "-machine", "q35", "-m"]).arg(self.ram_mb.to_string());
        if Path::new("/dev/kvm").exists() {
            cmd.args(["-enable-kvm", "-cpu", "host"]);
        } else {
            cmd.args(["-cpu", "max"]);
        }
        let cpus = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).max(1));
        cmd.arg("-smp").arg(cpus.to_string());
        cmd.arg("-drive").arg(format!("file={},format=qcow2", esc(&self.disk())));
        if self.iso.is_file() {
            cmd.arg("-drive").arg(format!("file={},media=cdrom,readonly=on", esc(&self.iso)));
        }
        // order=cd: сначала диск, а пока он пустой, загрузка идёт с ISO
        cmd.args(["-boot", "order=cd,menu=on", "-nic", "user,model=e1000e"]);
        cmd.args(["-vga", "virtio", "-display", "gtk"]);
        cmd.args(["-device", "qemu-xhci", "-device", "usb-tablet"]);
        cmd.arg("-qmp").arg(format!("unix:{},server=on,wait=off", esc(&self.socket())));
        let mut child = cmd.stderr(log).spawn().map_err(|e| format!("Не запустился QEMU: {e}"))?;
        std::thread::sleep(Duration::from_millis(500));
        if let Ok(Some(status)) = child.try_wait() {
            if !status.success() {
                return Err(std::fs::read_to_string(log_path).unwrap_or_else(|_| status.to_string()));
            }
        }
        std::thread::spawn(move || child.wait()); // чтобы не оставались зомби-процессы
        Ok(())
    }

    /// Команда работающей виртуалке через QMP.
    fn qmp(&self, command: &str) -> std::io::Result<()> {
        let mut stream = UnixStream::connect(self.socket())?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut line = String::new();
        reader.read_line(&mut line)?; // приветствие
        for c in ["qmp_capabilities", command] {
            writeln!(stream, "{{\"execute\":\"{c}\"}}")?;
            line.clear();
            reader.read_line(&mut line)?;
        }
        Ok(())
    }
}

fn create(mut vm: Vm) -> Result<Vm, String> {
    vm.dir = vm.dir.join(&vm.name);
    std::fs::create_dir_all(&vm.dir).map_err(text)?;
    if vm.disk().exists() {
        return Err("В этой папке уже есть disk.qcow2".into());
    }
    let out = Command::new("qemu-img")
        .args(["create", "-f", "qcow2"])
        .arg(vm.disk())
        .arg(format!("{}G", vm.disk_gb))
        .output()
        .map_err(|e| format!("Не запустился qemu-img: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(vm)
}

const INK: egui::Color32 = egui::Color32::BLACK;

/// Главная кнопка: чёрная «пилюля», как в exStore Lite.
fn pill(label: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE)).fill(INK)
}

fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let font = egui::FontData::from_static(include_bytes!("../assets/Unbounded-Black.ttf"));
    fonts.font_data.insert("unbounded".into(), font);
    fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "unbounded".into());
    ctx.set_fonts(fonts);

    let mut s = (*ctx.style()).clone();
    s.visuals = egui::Visuals::light();
    s.visuals.panel_fill = egui::Color32::WHITE;
    s.visuals.window_fill = egui::Color32::WHITE;
    let w = &mut s.visuals.widgets;
    w.noninteractive.fg_stroke.color = INK;
    for (v, gray) in [(&mut w.inactive, 255), (&mut w.hovered, 232), (&mut w.active, 210), (&mut w.open, 232)] {
        v.weak_bg_fill = egui::Color32::from_gray(gray);
        v.fg_stroke.color = INK;
        v.bg_stroke = egui::Stroke::new(2.0, INK);
        v.rounding = egui::Rounding::same(14.0);
    }
    for font in s.text_styles.values_mut() {
        font.size *= 0.92;
    }
    s.spacing.button_padding = egui::vec2(14.0, 8.0);
    s.spacing.item_spacing = egui::vec2(10.0, 10.0);
    ctx.set_style(s);
}

struct Wizard {
    step: usize,
    vm: Vm,
}

#[derive(Default)]
struct App {
    vms: Vec<Vm>,
    running: Vec<bool>,
    checked: Option<Instant>,
    wizard: Option<Wizard>,
    error: String,
}

impl App {
    fn load() -> Self {
        let mut app = Self::default();
        if let Ok(data) = std::fs::read(config()) {
            match serde_json::from_slice(&data) {
                Ok(vms) => app.vms = vms,
                Err(e) => {
                    let _ = std::fs::rename(config(), config().with_extension("bak"));
                    app.error = format!("Список повреждён, сохранён как vms.bak: {e}");
                }
            }
        }
        app
    }

    fn save(&mut self) {
        let path = config();
        let result = std::fs::create_dir_all(home().join(".config/qhel"))
            .and_then(|_| std::fs::write(path, serde_json::to_vec_pretty(&self.vms)?));
        if let Err(e) = result {
            self.error = format!("Не удалось сохранить список: {e}");
        }
        self.checked = None;
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        if self.vms.is_empty() {
            ui.label("Пока нет виртуалок. Нажми «Новая виртуалка».");
        }
        let mut action = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, vm) in self.vms.iter().enumerate() {
                let on = self.running.get(i).copied().unwrap_or(false);
                egui::Frame::group(ui.style()).rounding(18.0).stroke(egui::Stroke::new(2.0, INK)).inner_margin(14.0).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.strong(&vm.name);
                            let state = if on { "работает" } else { "выключена" };
                            ui.label(format!("{} МБ ОЗУ · {} ГБ · {state}", vm.ram_mb, vm.disk_gb));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.menu_button("Меню", |ui| {
                                let items: &[(&str, &str)] = if on {
                                    &[("Выключить", "system_powerdown"), ("Перезагрузить", "system_reset"), ("Выключить принудительно", "quit")]
                                } else {
                                    &[("Запустить", "start"), ("Убрать из списка (файлы останутся)", "remove")]
                                };
                                for (label, command) in items {
                                    if ui.button(*label).clicked() {
                                        action = Some((i, *command));
                                        ui.close_menu();
                                    }
                                }
                            });
                            if !on && ui.add(pill("Запустить")).clicked() {
                                action = Some((i, "start"));
                            }
                        });
                    });
                });
            }
        });
        let Some((i, command)) = action else { return };
        match command {
            "remove" => {
                self.vms.remove(i);
                self.save();
            }
            "start" => self.error = self.vms[i].start().err().unwrap_or_default(),
            _ => self.error = self.vms[i].qmp(command).err().map(text).unwrap_or_default(),
        }
        self.checked = None;
    }

    fn wizard_ui(&mut self, ui: &mut egui::Ui, mut w: Wizard) {
        ui.heading(format!("Шаг {} из 5", w.step + 1));
        let vm = &mut w.vm;
        let ok = match w.step {
            0 => {
                ui.label("Название виртуалки (буквы, цифры, пробел, - и _)");
                ui.text_edit_singleline(&mut vm.name);
                !vm.name.trim().is_empty()
                    && vm.name.chars().all(|c| c.is_alphanumeric() || " -_".contains(c))
                    && !self.vms.iter().any(|v| v.name == vm.name)
            }
            1 => {
                ui.label("Сколько ОЗУ выделить");
                ui.add(egui::Slider::new(&mut vm.ram_mb, 512..=32768).step_by(512.0).suffix(" МБ"));
                true
            }
            2 => {
                ui.label("Сколько ГБ выделить на qcow2");
                ui.add(egui::DragValue::new(&mut vm.disk_gb).range(1..=2000).suffix(" ГБ"));
                true
            }
            3 => {
                ui.label("Образ ISO");
                if ui.button("Выбрать ISO…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("ISO", &["iso", "ISO"]).pick_file() {
                        vm.iso = p;
                    }
                }
                ui.monospace(vm.iso.display().to_string());
                vm.iso.is_file()
            }
            _ => {
                ui.label("Где хранить виртуалку (внутри будет папка с её названием)");
                if ui.button("Выбрать папку…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        vm.dir = p;
                    }
                }
                ui.monospace(vm.dir.display().to_string());
                !vm.dir.as_os_str().is_empty()
            }
        };
        ui.add_space(16.0);
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui.button("Отмена").clicked() {
                keep = false;
            }
            if w.step > 0 && ui.button("Назад").clicked() {
                w.step -= 1;
            }
            let next = if w.step == 4 { "Создать" } else { "Далее" };
            if ui.add_enabled(ok, pill(next)).clicked() {
                if w.step < 4 {
                    w.step += 1;
                } else {
                    match create(w.vm.clone()) {
                        Ok(vm) => {
                            self.vms.push(vm);
                            self.error.clear();
                            self.save();
                            keep = false;
                        }
                        Err(e) => self.error = e,
                    }
                }
            }
        });
        if keep {
            self.wizard = Some(w);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.checked.map_or(true, |t| t.elapsed() >= Duration::from_secs(1)) {
            self.running = self.vms.iter().map(Vm::running).collect();
            self.checked = Some(Instant::now());
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("QHEL");
                if self.wizard.is_none() && ui.add(pill("+ Новая виртуалка")).clicked() {
                    let vm = Vm { name: String::new(), ram_mb: 4096, disk_gb: 40, iso: PathBuf::new(), dir: home().join("QHEL") };
                    self.wizard = Some(Wizard { step: 0, vm });
                }
            });
        });
        if !self.error.is_empty() {
            egui::TopBottomPanel::bottom("error").show(ctx, |ui| {
                ui.colored_label(egui::Color32::DARK_RED, &self.error);
                if ui.button("Закрыть").clicked() {
                    self.error.clear();
                }
            });
        }
        egui::CentralPanel::default().show(ctx, |ui| match self.wizard.take() {
            Some(w) => self.wizard_ui(ui, w),
            None => self.list(ui),
        });
    }
}

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/qhel-icon.png")).expect("icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([760.0, 520.0])
            .with_app_id("qhel")
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native("QHEL", options, Box::new(|cc| {
        style(&cc.egui_ctx);
        Ok(Box::new(App::load()))
    }))
}
