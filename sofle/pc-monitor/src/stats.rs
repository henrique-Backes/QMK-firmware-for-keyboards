//! Valores enviados ao teclado e o formato do pacote.

use std::fmt;

/// Comando tratado em keymaps/vial/pc_stats.c.
pub const COMMAND: u8 = 0xA0;
/// Marca de valor indisponivel (a tela mostra "--").
pub const UNAVAILABLE: u8 = 0xFF;
pub const PACKET: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub cpu_load: Option<u8>,
    pub cpu_temp: Option<u8>,
    pub gpu_load: Option<u8>,
    pub gpu_temp: Option<u8>,
}

impl Stats {
    pub const SIMULATED: Stats = Stats {
        cpu_load: Some(45),
        cpu_temp: Some(62),
        gpu_load: Some(30),
        gpu_temp: Some(55),
    };

    /// Relatorio HID: o byte 0 e o identificador do relatorio.
    pub fn report(&self) -> [u8; PACKET + 1] {
        let mut report = [0; PACKET + 1];
        report[1] = COMMAND;
        let values = [self.cpu_load, self.cpu_temp, self.gpu_load, self.gpu_temp];
        for (slot, value) in report[2..].iter_mut().zip(values) {
            *slot = value.unwrap_or(UNAVAILABLE);
        }
        report
    }
}

/// Arredonda para o intervalo aceito pelo firmware (0 a 254).
pub fn to_byte(value: f64) -> Option<u8> {
    value
        .is_finite()
        .then(|| value.round().clamp(0.0, 254.0) as u8)
}

/// Contadores acumulados da CPU; `total` inclui o tempo ocioso.
#[derive(Clone, Copy, Default)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

/// Uso medio da CPU entre duas leituras.
pub fn cpu_usage(before: CpuTimes, now: CpuTimes) -> Option<u8> {
    let total = now.total.checked_sub(before.total)?;
    let idle = now.idle.checked_sub(before.idle)?;
    if total == 0 {
        return None;
    }
    to_byte(100.0 * total.saturating_sub(idle) as f64 / total as f64)
}

/// GPU escolhida pelo numero ou, sem ele, a de maior memoria dedicada.
pub fn choose_gpu(memories: &[u64], wanted: Option<usize>) -> Option<usize> {
    match wanted {
        Some(index) => (index < memories.len()).then_some(index),
        None => (0..memories.len()).rev().max_by_key(|&i| memories[i]),
    }
}

impl fmt::Display for Stats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = |v: Option<u8>| v.map_or("--".to_string(), |v| v.to_string());
        write!(
            f,
            "CPU {}% {}C | GPU {}% {}C",
            text(self.cpu_load),
            text(self.cpu_temp),
            text(self.gpu_load),
            text(self.gpu_temp)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_report() {
        let report = Stats::SIMULATED.report();
        assert_eq!(report[..6], [0, 0xA0, 45, 62, 30, 55]);
        assert!(report[6..].iter().all(|&b| b == 0));
    }

    #[test]
    fn marks_missing_values() {
        assert_eq!(Stats::default().report()[2..6], [0xFF; 4]);
        assert_eq!(Stats::default().to_string(), "CPU --% --C | GPU --% --C");
    }

    #[test]
    fn computes_cpu_usage() {
        let before = CpuTimes {
            idle: 100,
            total: 200,
        };
        let now = CpuTimes {
            idle: 175,
            total: 300,
        };
        assert_eq!(cpu_usage(before, now), Some(25));
        assert_eq!(cpu_usage(now, now), None);
        assert_eq!(cpu_usage(now, before), None);
    }

    #[test]
    fn prefers_dedicated_gpu() {
        assert_eq!(choose_gpu(&[0, 8 << 30], None), Some(1));
        assert_eq!(choose_gpu(&[4, 4], None), Some(0)); // empate: a primeira
        assert_eq!(choose_gpu(&[0, 8], Some(0)), Some(0));
        assert_eq!(choose_gpu(&[0, 8], Some(2)), None);
        assert_eq!(choose_gpu(&[], None), None);
    }

    #[test]
    fn limits_values() {
        assert_eq!(to_byte(12.5), Some(13));
        assert_eq!(to_byte(-3.0), Some(0));
        assert_eq!(to_byte(900.0), Some(254));
        assert_eq!(to_byte(f64::NAN), None);
    }
}
