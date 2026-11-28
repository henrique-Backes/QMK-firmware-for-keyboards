//! Detecta quem mais esta usando o teclado: o programa do Vial ou qualquer
//! processo (como um navegador no vial.rocks) com o mesmo hidraw aberto.
//!
//! Processos de outros usuarios nao sao visiveis sem root.

use std::fs;
use std::path::Path;

#[derive(Default)]
pub struct Detector;

impl Detector {
    /// Motivo para pausar o envio, se houver.
    #[cfg(target_os = "linux")]
    pub fn blocker(&mut self, keyboard: &mut crate::keyboard::Keyboard) -> Option<String> {
        let device = keyboard.path();
        find_blocker(
            Path::new("/proc"),
            std::process::id(),
            device.as_deref().map(Path::new),
        )
    }
}

/// Nome do processo em /proc/N/comm (o kernel corta em 15 caracteres).
fn is_vial(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "vial" || name.starts_with("vial-") // "vial-" cobre o AppImage
}

fn find_blocker(processes: &Path, own: u32, device: Option<&Path>) -> Option<String> {
    for entry in fs::read_dir(processes).ok()?.flatten() {
        let number: Option<u32> = entry.file_name().to_str().and_then(|n| n.parse().ok());
        if number.is_none() || number == Some(own) {
            continue;
        }
        let folder = entry.path();
        let name = super::read_text(&folder.join("comm")).unwrap_or_default();
        if is_vial(&name) {
            return Some("o Vial esta aberto".into());
        }
        let Some(device) = device else { continue };
        let holds_keyboard = fs::read_dir(folder.join("fd"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|open| fs::read_link(open.path()).is_ok_and(|target| target == device));
        if holds_keyboard {
            return Some(format!("{name} esta usando o teclado"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::fake_tree;
    use super::*;

    #[test]
    fn recognizes_vial_names() {
        assert!(is_vial("Vial"));
        assert!(is_vial("Vial-v0.7.5-x86"));
        assert!(!is_vial("vialink"));
        assert!(!is_vial("sofle-monitor"));
    }

    #[test]
    fn finds_vial_process_but_not_itself() {
        let root = fake_tree("proc", &[("12/comm", "bash\n"), ("34/comm", "Vial\n")]);
        assert!(find_blocker(&root, 1, None).is_some());
        assert!(find_blocker(&root, 34, None).is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn finds_process_holding_the_keyboard() {
        let root = fake_tree("fd", &[("56/comm", "chrome\n"), ("56/fd/.keep", "")]);
        std::os::unix::fs::symlink("/dev/hidraw3", root.join("56/fd/7")).unwrap();
        let reason = find_blocker(&root, 1, Some(Path::new("/dev/hidraw3")));
        assert_eq!(reason.as_deref(), Some("chrome esta usando o teclado"));
        assert!(find_blocker(&root, 1, Some(Path::new("/dev/hidraw4"))).is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
