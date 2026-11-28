//! Leituras e integracao com o Windows.

mod cpu;
mod gpu;
pub mod install;
mod pawnio;
pub mod vial;

use crate::stats::Stats;

pub struct Sensors {
    load: cpu::Load,
    temperature: cpu::Temperature,
    gpu: gpu::Gpu,
}

impl Sensors {
    pub fn new(gpu_index: Option<usize>) -> Self {
        Self {
            load: cpu::Load::new(),
            temperature: cpu::Temperature::new(),
            gpu: gpu::Gpu::new(gpu_index),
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
        let mut text = format!("CPU: {}", self.temperature.cpu_name());
        text.push_str(&format!("\n{}", self.gpu.description()));
        for warning in self.warnings() {
            text.push_str(&format!("\nAviso: {warning}"));
        }
        text
    }
}

/// Fecha a janela de console quando o programa inicia com o Windows.
pub fn hide_console() {
    // SAFETY: sem argumentos; falhar apenas mantem o console aberto.
    unsafe { windows_sys::Win32::System::Console::FreeConsole() };
}

/// Texto UTF-16 terminado em zero, para as funcoes do Windows.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Le um texto UTF-16 ate o primeiro zero.
fn from_wide(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}
