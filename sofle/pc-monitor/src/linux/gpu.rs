//! GPUs: NVIDIA pela biblioteca do driver (NVML); as demais por /sys.
//!
//! A AMD (amdgpu) informa uso e temperatura. A Intel normalmente nao informa
//! o uso por /sys, e so alguns modelos informam a temperatura.

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
use super::nvml;
use super::{read_degrees, read_text, temperature_input};
use crate::stats::{choose_gpu, to_byte};

const NVIDIA: &str = "0x10de";

enum Source {
    Sysfs {
        busy: Option<PathBuf>,
        temperature: Option<PathBuf>,
    },
    #[cfg(target_os = "linux")]
    Nvidia(nvml::Device),
}

struct Card {
    name: String,
    memory: u64, // memoria dedicada, usada para escolher a placa
    source: Source,
}

/// Placas listadas em /sys/class/drm (card0, card1...).
fn sysfs_cards(drm: &Path, skip_nvidia: bool) -> Vec<Card> {
    let mut numbers: Vec<u32> = fs::read_dir(drm)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            // Ignora as saidas de video, como card0-HDMI-A-1.
            entry.file_name().to_str()?.strip_prefix("card")?.parse().ok()
        })
        .collect();
    numbers.sort_unstable();

    numbers
        .into_iter()
        .filter_map(|number| {
            let device = drm.join(format!("card{number}")).join("device");
            let vendor = read_text(&device.join("vendor"))?;
            if skip_nvidia && vendor == NVIDIA {
                return None; // ja listada pela NVML
            }
            let maker = match vendor.as_str() {
                "0x1002" => "AMD",
                "0x8086" => "Intel",
                NVIDIA => "NVIDIA",
                other => other,
            };
            let busy = Some(device.join("gpu_busy_percent")).filter(|path| path.exists());
            let temperature = fs::read_dir(device.join("hwmon"))
                .into_iter()
                .flatten()
                .flatten()
                .find_map(|entry| temperature_input(&entry.path(), &["edge"]));
            let memory = read_text(&device.join("mem_info_vram_total"))
                .and_then(|text| text.parse().ok())
                .unwrap_or(0);
            Some(Card {
                name: format!("{maker} (card{number})"),
                memory,
                source: Source::Sysfs { busy, temperature },
            })
        })
        .collect()
}

pub struct Gpu {
    drm: PathBuf,
    wanted: Option<usize>,
    #[cfg(target_os = "linux")]
    nvml: Option<nvml::Nvml>,
    cards: Vec<Card>,
    selected: Option<usize>,
}

impl Gpu {
    pub fn new(drm: &Path, wanted: Option<usize>) -> Self {
        let mut gpu = Self {
            drm: drm.to_path_buf(),
            wanted,
            #[cfg(target_os = "linux")]
            nvml: nvml::Nvml::load(),
            cards: Vec::new(),
            selected: None,
        };
        gpu.discover();
        gpu
    }

    fn discover(&mut self) {
        #[allow(unused_mut)]
        let mut cards: Vec<Card> = Vec::new();
        #[cfg(target_os = "linux")]
        if let Some(library) = &self.nvml {
            cards.extend(library.devices().into_iter().map(|(device, name, memory)| Card {
                name,
                memory,
                source: Source::Nvidia(device),
            }));
        }
        let has_nvml = !cards.is_empty();
        cards.extend(sysfs_cards(&self.drm, has_nvml));

        let memories: Vec<u64> = cards.iter().map(|card| card.memory).collect();
        self.selected = choose_gpu(&memories, self.wanted);
        self.cards = cards;
    }

    /// (uso, temperatura)
    pub fn read(&mut self) -> (Option<u8>, Option<u8>) {
        if self.selected.is_none() {
            self.discover();
        }
        let Some(card) = self.selected.and_then(|i| self.cards.get(i)) else {
            return (None, None);
        };
        match &card.source {
            Source::Sysfs { busy, temperature } => (
                busy.as_deref()
                    .and_then(read_text)
                    .and_then(|text| text.parse::<f64>().ok())
                    .and_then(to_byte),
                temperature.as_deref().and_then(read_degrees),
            ),
            #[cfg(target_os = "linux")]
            Source::Nvidia(device) => match &self.nvml {
                Some(library) => (library.usage(*device), library.temperature(*device)),
                None => (None, None),
            },
        }
    }

    pub fn problem(&self) -> Option<String> {
        let Some(card) = self.selected.and_then(|i| self.cards.get(i)) else {
            return Some("GPU: nenhuma placa encontrada com esse numero (veja --listar)".into());
        };
        match &card.source {
            Source::Sysfs { busy, temperature } => {
                let missing = match (busy, temperature) {
                    (None, None) => "uso e temperatura",
                    (None, Some(_)) => "uso",
                    (Some(_), None) => "temperatura",
                    (Some(_), Some(_)) => return None,
                };
                Some(format!("GPU: o driver nao informa {missing}"))
            }
            #[cfg(target_os = "linux")]
            Source::Nvidia(_) => None,
        }
    }

    pub fn description(&self) -> String {
        let lines: Vec<String> = self
            .cards
            .iter()
            .enumerate()
            .map(|(i, card)| {
                let mark = if Some(i) == self.selected {
                    " <- em uso"
                } else {
                    ""
                };
                let memory = card.memory as f64 / f64::from(1 << 30);
                format!("GPU {i}: {} ({memory:.1} GB dedicados){mark}", card.name)
            })
            .collect();
        if lines.is_empty() {
            "GPU: nenhuma encontrada".into()
        } else {
            lines.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake_tree;
    use super::*;

    #[test]
    fn reads_amd_card_and_prefers_more_memory() {
        let root = fake_tree(
            "drm",
            &[
                ("card0/device/vendor", "0x8086\n"),
                ("card1/device/vendor", "0x1002\n"),
                ("card1/device/gpu_busy_percent", "37\n"),
                ("card1/device/mem_info_vram_total", "8589934592\n"),
                ("card1/device/hwmon/hwmon4/temp1_input", "61000"),
                ("card1/device/hwmon/hwmon4/temp1_label", "edge\n"),
                ("card1-HDMI-A-1/status", "connected"),
            ],
        );
        let mut gpu = Gpu {
            drm: root.clone(),
            wanted: None,
            #[cfg(target_os = "linux")]
            nvml: None,
            cards: Vec::new(),
            selected: None,
        };
        assert_eq!(gpu.read(), (Some(37), Some(61)));
        assert!(gpu.problem().is_none());
        assert_eq!(gpu.cards.len(), 2);

        gpu.wanted = Some(0); // Intel integrada: sem dados
        gpu.discover();
        assert_eq!(gpu.read(), (None, None));
        assert!(gpu.problem().unwrap().contains("uso e temperatura"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn skips_nvidia_already_listed() {
        let root = fake_tree("nvidia", &[("card0/device/vendor", "0x10de\n")]);
        assert!(sysfs_cards(&root, true).is_empty());
        assert_eq!(sysfs_cards(&root, false).len(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
