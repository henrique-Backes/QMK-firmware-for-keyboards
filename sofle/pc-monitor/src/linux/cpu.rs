//! Uso da CPU por /proc/stat e temperatura pelos sensores do kernel (hwmon).

use std::fs;
use std::path::{Path, PathBuf};

use super::{read_degrees, read_text, temperature_input};
use crate::stats::{cpu_usage, CpuTimes};

/// Drivers de temperatura, em ordem de preferencia, e os rotulos desejados.
const DRIVERS: [(&str, &[&str]); 4] = [
    ("k10temp", &["Tdie", "Tctl"]),  // AMD
    ("zenpower", &["Tdie", "Tctl"]), // AMD, driver alternativo
    ("coretemp", &["Package id 0"]), // Intel
    ("cpu_thermal", &[]),            // placas ARM
];

/// Linha "cpu  user nice system idle iowait irq softirq steal guest guest_nice".
/// O tempo de convidado ja esta contado em user e nice.
fn parse_stat(text: &str) -> Option<CpuTimes> {
    let line = text.lines().find(|line| line.starts_with("cpu "))?;
    let ticks: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map_while(|field| field.parse().ok())
        .collect();
    if ticks.len() < 4 {
        return None;
    }
    Some(CpuTimes {
        idle: ticks[3] + ticks.get(4).copied().unwrap_or(0),
        total: ticks.iter().take(8).sum(),
    })
}

pub struct Load {
    source: PathBuf,
    previous: Option<CpuTimes>,
}

impl Load {
    pub fn new(source: &Path) -> Self {
        let mut load = Self {
            source: source.to_path_buf(),
            previous: None,
        };
        load.previous = load.sample();
        load
    }

    fn sample(&self) -> Option<CpuTimes> {
        parse_stat(&fs::read_to_string(&self.source).ok()?)
    }

    /// Uso medio desde a leitura anterior.
    pub fn read(&mut self) -> Option<u8> {
        let now = self.sample();
        let before = std::mem::replace(&mut self.previous, now);
        cpu_usage(before?, now?)
    }
}

fn find_sensor(hwmon: &Path) -> Option<PathBuf> {
    let folders: Vec<(String, PathBuf)> = fs::read_dir(hwmon)
        .ok()?
        .flatten()
        .filter_map(|entry| Some((read_text(&entry.path().join("name"))?, entry.path())))
        .collect();
    DRIVERS.iter().find_map(|(driver, labels)| {
        folders
            .iter()
            .filter(|(name, _)| name == driver)
            .find_map(|(_, folder)| temperature_input(folder, labels))
    })
}

pub struct Temperature {
    hwmon: PathBuf,
    sensor: Option<PathBuf>,
}

impl Temperature {
    pub fn new(hwmon: &Path) -> Self {
        Self {
            hwmon: hwmon.to_path_buf(),
            sensor: find_sensor(hwmon),
        }
    }

    pub fn read(&mut self) -> Option<u8> {
        if self.sensor.is_none() {
            self.sensor = find_sensor(&self.hwmon);
        }
        let degrees = read_degrees(self.sensor.as_ref()?);
        if degrees.is_none() {
            self.sensor = None; // o numero do hwmon pode mudar
        }
        degrees
    }

    pub fn problem(&self) -> Option<String> {
        self.sensor.is_none().then(|| {
            "temperatura da CPU: nenhum sensor encontrado (modulos k10temp ou coretemp)".into()
        })
    }
}

pub fn model_name(cpuinfo: &str) -> &str {
    cpuinfo
        .lines()
        .find(|line| line.starts_with("model name"))
        .and_then(|line| line.split_once(':'))
        .map_or("desconhecida", |(_, name)| name.trim())
}

#[cfg(test)]
mod tests {
    use super::super::fake_tree;
    use super::*;

    #[test]
    fn parses_stat() {
        let times = parse_stat("cpu  10 0 20 60 10 0 0 0 5 0\ncpu0 1 1 1 1\n").unwrap();
        assert_eq!((times.idle, times.total), (70, 100));
        assert!(parse_stat("cpu0 1 2 3 4").is_none());
        assert!(parse_stat("cpu  1 2").is_none());
    }

    #[test]
    fn computes_load_between_samples() {
        let root = fake_tree("stat", &[("stat", "cpu  10 0 10 80 0 0 0 0\n")]);
        let mut load = Load::new(&root.join("stat"));
        fs::write(root.join("stat"), "cpu  35 0 35 130 0 0 0 0\n").unwrap();
        assert_eq!(load.read(), Some(50));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn prefers_cpu_driver() {
        let root = fake_tree(
            "hwmon",
            &[
                ("hwmon0/name", "nvme\n"),
                ("hwmon0/temp1_input", "30000"),
                ("hwmon1/name", "coretemp\n"),
                ("hwmon1/temp1_input", "48000"),
                ("hwmon1/temp1_label", "Package id 0\n"),
                ("hwmon1/temp2_input", "47000"),
            ],
        );
        let mut temperature = Temperature::new(&root);
        assert_eq!(temperature.read(), Some(48));
        assert!(temperature.problem().is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_model_name() {
        let info = "processor\t: 0\nmodel name\t: AMD Ryzen 5\n";
        assert_eq!(model_name(info), "AMD Ryzen 5");
        assert_eq!(model_name(""), "desconhecida");
    }
}
