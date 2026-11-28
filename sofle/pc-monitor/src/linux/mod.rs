//! Leituras e integracao com o Linux.
//!
//! As leituras recebem a pasta de origem, para os testes poderem usar copias
//! simuladas de /proc e /sys.

mod cpu;
mod gpu;
pub mod install;
#[cfg(target_os = "linux")]
mod nvml;
pub mod vial;

use std::fs;
use std::path::{Path, PathBuf};

use crate::stats::{to_byte, Stats};

pub struct Sensors {
    load: cpu::Load,
    temperature: cpu::Temperature,
    gpu: gpu::Gpu,
}

impl Sensors {
    pub fn new(gpu_index: Option<usize>) -> Self {
        Self {
            load: cpu::Load::new(Path::new("/proc/stat")),
            temperature: cpu::Temperature::new(Path::new("/sys/class/hwmon")),
            gpu: gpu::Gpu::new(Path::new("/sys/class/drm"), gpu_index),
        }
    }

    pub fn read(&mut self) -> Stats {
        let (gpu_load, gpu_temp) = self.gpu.read();
        Stats {
            cpu_load: self.load.read(),
            cpu_temp: self.temperature.read(),
            gpu_load,
            gpu_temp,
        }
    }

    /// Motivos de algum valor aparecer como "--".
    pub fn warnings(&self) -> Vec<String> {
        [self.temperature.problem(), self.gpu.problem()]
            .into_iter()
            .flatten()
            .collect()
    }

    pub fn description(&self) -> String {
        let info = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let mut text = format!("CPU: {}", cpu::model_name(&info));
        text.push_str(&format!("\n{}", self.gpu.description()));
        for warning in self.warnings() {
            text.push_str(&format!("\nAviso: {warning}"));
        }
        text
    }
}

/// No Linux o programa roda como servico, sem janela para esconder.
pub fn hide_console() {}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
}

/// Arquivo temp*_input de uma pasta hwmon: o primeiro rotulo preferido que
/// existir ou, sem ele, o de menor numero.
fn temperature_input(folder: &Path, preferred: &[&str]) -> Option<PathBuf> {
    let mut inputs: Vec<(u32, String)> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_prefix("temp")?.strip_suffix("_input")?;
            let label = folder.join(format!("temp{number}_label"));
            Some((number.parse().ok()?, read_text(&label).unwrap_or_default()))
        })
        .collect();
    inputs.sort();

    let number = preferred
        .iter()
        .find_map(|wanted| inputs.iter().find(|(_, label)| label == wanted))
        .or_else(|| inputs.first())?
        .0;
    Some(folder.join(format!("temp{number}_input")))
}

/// O kernel informa a temperatura em milesimos de grau.
fn read_degrees(path: &Path) -> Option<u8> {
    let degrees = read_text(path)?.parse::<i64>().ok()? as f64 / 1000.0;
    (degrees > 0.0 && degrees < 150.0)
        .then(|| to_byte(degrees))
        .flatten()
}

/// Cria uma pasta temporaria com os arquivos pedidos (so para testes).
#[cfg(test)]
fn fake_tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("sofle-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_preferred_label_or_lowest_number() {
        let root = fake_tree(
            "label",
            &[
                ("temp3_input", "1"),
                ("temp3_label", "Tdie\n"),
                ("temp1_input", "1"),
                ("temp1_label", "Tctl\n"),
            ],
        );
        let pick = |labels: &[&str]| temperature_input(&root, labels).unwrap();
        assert_eq!(pick(&["Tdie", "Tctl"]), root.join("temp3_input"));
        assert_eq!(pick(&["outro"]), root.join("temp1_input"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn converts_millidegrees() {
        let root = fake_tree("degrees", &[("a", "52500\n"), ("b", "0"), ("c", "x")]);
        assert_eq!(read_degrees(&root.join("a")), Some(53));
        assert_eq!(read_degrees(&root.join("b")), None);
        assert_eq!(read_degrees(&root.join("c")), None);
        fs::remove_dir_all(root).unwrap();
    }
}
