//! Ovoz: press a key (Fn+Home), say a task, and Claude Code opens with it. Speech never leaves the computer as
//! audio: tinyasr turns it into text here, and only the text goes to Claude.

mod config;
mod speech;
mod task;
#[cfg(windows)]
mod win;

use std::path::{Path, PathBuf};

use config::Config;
use speech::{Heard, Recognizer};

const USAGE: &str = "ovoz              tugmani kutadi (birinchi safar uni so'raydi)
ovoz setup        tugmani qaytadan tanlash
ovoz wav FAYL     yozuvni matnga aylantirib ko'rsatadi (16 kHz, mono, 16 bit); Claude ochilmaydi";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => run(false),
        ["setup"] => run(true),
        ["wav", file] => wav(file),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = r {
        eprintln!("\n{e}");
        // started by a double click, the window would close before the message is read
        if cfg!(windows) && args.is_empty() {
            eprintln!("\nYopish uchun Enter bosing.");
            let _ = std::io::stdin().read_line(&mut String::new());
        }
        std::process::exit(1);
    }
}

fn program_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn load_config() -> Result<Config, String> {
    let home = std::env::home_dir().unwrap_or_default();
    let path = program_dir().join("ovoz.conf");
    match std::fs::read_to_string(&path) {
        Ok(s) => Config::parse(&s, &home),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::new(&home)),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn load_recognizer(c: &Config) -> Result<Recognizer, String> {
    // next to the program, or the repository's when run from there with cargo
    let dirs = [program_dir().join("models"), PathBuf::from("models"), PathBuf::from("../models")];
    let dir = dirs.iter().find(|d| d.is_dir()).ok_or_else(|| format!("{} papkasi topilmadi", dirs[0].display()))?;
    Recognizer::load(dir, &c.model, &c.lang)
}

fn wav(file: &str) -> Result<(), String> {
    let err = |e: hound::Error| format!("{file}: {e}");
    let mut r = hound::WavReader::open(file).map_err(err)?;
    let s = r.spec();
    if (s.channels, s.sample_rate, s.bits_per_sample, s.sample_format) != (1, tinyasr::SAMPLE_RATE, 16, hound::SampleFormat::Int) {
        return Err(format!("{file}: 16 kHz, mono, 16 bit bo'lishi kerak"));
    }
    let pcm = r.samples::<i16>().collect::<Result<Vec<_>, _>>().map_err(err)?;
    let rec = load_recognizer(&load_config()?)?;
    let mut l = rec.listen();
    // as from the microphone, 0.1 s at a time
    for x in pcm.chunks(1600) {
        if l.push(x) != Heard::More {
            break;
        }
    }
    println!("{}", l.text());
    Ok(())
}

#[cfg(not(windows))]
fn run(_setup: bool) -> Result<(), String> {
    Err(format!("Tugma va mikrofon faqat Windows'da ishlaydi.\n\n{USAGE}"))
}

#[cfg(windows)]
fn run(setup: bool) -> Result<(), String> {
    if !win::only_instance() {
        return Err("Ovoz allaqachon ishlab turibdi.".into());
    }
    let mut c = load_config()?;
    let claude = win::find_claude().ok_or(
        "Claude Code topilmadi. PowerShell'da shu buyruq bilan o'rnating, keyin `claude` deb yozib hisobingizga kiring:\n\n    irm https://claude.ai/install.ps1 | iex",
    )?;
    let keys = win::watch_keys()?;
    let key = match c.hotkey {
        Some(k) if !setup => k,
        _ => {
            let k = learn(&keys)?;
            c.hotkey = Some(k);
            let path = program_dir().join("ovoz.conf");
            std::fs::write(&path, c.text()).map_err(|e| format!("{}: {e}", path.display()))?;
            k
        }
    };
    win::only(key);
    println!("Yuklanmoqda...");
    let rec = load_recognizer(&c)?;
    println!("Tayyor. Tugmani bosing va topshiriqni ayting. To'xtatish uchun shu oynani yoping.");
    loop {
        while keys.try_recv().is_ok() {} // presses while the last task was being recognized
        keys.recv().map_err(|e| e.to_string())?;
        if let Err(e) = one_task(&rec, &keys, &claude, &c.folder) {
            win::beep(300, 400);
            println!("{e}");
        }
    }
}

/// Listens until the speaker stops, or the key is pressed again, and opens Claude.
#[cfg(windows)]
fn one_task(rec: &Recognizer, keys: &std::sync::mpsc::Receiver<config::Key>, claude: &Path, folder: &Path) -> Result<(), String> {
    win::beep(900, 120); // before the microphone opens, so it isn't recorded
    let mut mic = win::Mic::open()?;
    println!("\nTinglayapman...");
    let mut l = rec.listen();
    loop {
        match l.push(&mic.read()?) {
            Heard::Nothing => return Err("Hech narsa eshitilmadi.".into()),
            Heard::More if keys.try_recv().is_err() => {}
            _ => break,
        }
    }
    drop(mic);
    win::beep(600, 120);
    let text = l.text();
    let prompt = task::prompt(&text).ok_or("Hech narsa eshitilmadi.")?;
    println!("Topshiriq: {text}");
    win::open_claude(claude, &prompt, folder)
}

/// Asks for Home and then Fn+Home: if the keyboard sends the same code for both, no program can tell them apart.
#[cfg(windows)]
fn learn(keys: &std::sync::mpsc::Receiver<config::Key>) -> Result<config::Key, String> {
    use std::time::Duration;
    // some keyboards send a code for Fn too: the key is the last one of the burst
    let press = |wait: u64| {
        let mut k = keys.recv_timeout(Duration::from_secs(wait)).ok()?;
        while let Ok(next) = keys.recv_timeout(Duration::from_millis(700)) {
            k = next;
        }
        Some(k)
    };
    while press(1).is_some() {} // the Enter that started the program
    println!("1) Home tugmasini O'ZINI bosing (Fn'siz)...");
    let home = press(30).ok_or("Home bosilmadi. `ovoz setup` bilan qayta urinib ko'ring.")?;
    println!("2) Endi Fn+Home ni bosing...");
    match press(15) {
        Some(k) if k != home => {
            println!("Fn+Home eslab qolindi.");
            return Ok(k);
        }
        Some(_) => println!("Bu klaviaturada Fn+Home va Home bir xil kod yuboradi, dastur ularni ajrata olmaydi."),
        None => println!("Bu klaviatura Fn+Home bosilganini Windows'ga bildirmaydi."),
    }
    println!("Boshqa tugma yoki birikmani bosing (masalan, Ctrl+Home)...");
    loop {
        match press(60).ok_or("Tugma tanlanmadi. `ovoz setup` bilan qayta urinib ko'ring.")? {
            k if k == home => println!("Bu oddiy Home: uni band qilsak, matnda ishlamay qoladi. Boshqasini bosing..."),
            k => {
                println!("Eslab qolindi.");
                return Ok(k);
            }
        }
    }
}
