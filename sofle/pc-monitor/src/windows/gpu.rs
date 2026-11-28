//! GPU pelo proprio Windows (qualquer fabricante), como no Gerenciador de
//! Tarefas: temperatura pelo D3DKMT e uso pelos contadores "GPU Engine".

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERINFO,
    D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER,
    D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, D3DKMT_SEGMENTSIZEINFO,
    KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_ADAPTERREGISTRYINFO, KMTQAITYPE_ADAPTERTYPE,
    KMTQAITYPE_GETSEGMENTSIZE, KMTQUERYADAPTERINFOTYPE,
};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA,
};

use super::{from_wide, wide};
use crate::stats::{choose_gpu, to_byte};

const RENDER_SUPPORTED: u32 = 1;
const SOFTWARE_DEVICE: u32 = 1 << 2;

struct Adapter {
    handle: u32,
    luid: (u32, u32), // parte alta, parte baixa
    name: String,
    dedicated_memory: u64,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        let close = D3DKMT_CLOSEADAPTER {
            hAdapter: self.handle,
        };
        // SAFETY: identificador devolvido pela enumeracao, fechado uma vez.
        unsafe { D3DKMTCloseAdapter(&close) };
    }
}

/// Preenche `data` com a informacao pedida sobre o adaptador.
///
/// # Safety
/// `T` precisa ser a estrutura que o Windows espera para `kind`.
unsafe fn query<T>(handle: u32, kind: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> bool {
    let mut request = D3DKMT_QUERYADAPTERINFO {
        hAdapter: handle,
        Type: kind,
        pPrivateDriverData: (data as *mut T).cast::<c_void>(),
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    unsafe { D3DKMTQueryAdapterInfo(&mut request) >= 0 }
}

/// GPUs fisicas instaladas (ignora o adaptador de software do Windows).
fn adapters() -> Vec<Adapter> {
    let mut list: [D3DKMT_ADAPTERINFO; 16] = unsafe { zeroed() };
    let mut request = D3DKMT_ENUMADAPTERS2 {
        NumAdapters: list.len() as u32,
        pAdapters: list.as_mut_ptr(),
    };
    // SAFETY: o vetor tem NumAdapters posicoes.
    if unsafe { D3DKMTEnumAdapters2(&mut request) } < 0 {
        return Vec::new();
    }

    let mut found = Vec::new();
    for info in list.iter().take(request.NumAdapters as usize) {
        let mut adapter = Adapter {
            handle: info.hAdapter,
            luid: (info.AdapterLuid.HighPart as u32, info.AdapterLuid.LowPart),
            name: "GPU".into(),
            dedicated_memory: 0,
        };

        let mut kind = 0u32;
        // SAFETY: D3DKMT_ADAPTERTYPE e um campo de bits de 32 bits.
        let known = unsafe { query(adapter.handle, KMTQAITYPE_ADAPTERTYPE, &mut kind) };
        if !known || kind & SOFTWARE_DEVICE != 0 || kind & RENDER_SUPPORTED == 0 {
            continue; // o Drop fecha o adaptador
        }

        // SAFETY: estruturas so de numeros, validas quando zeradas.
        unsafe {
            let mut memory: D3DKMT_SEGMENTSIZEINFO = zeroed();
            if query(adapter.handle, KMTQAITYPE_GETSEGMENTSIZE, &mut memory) {
                adapter.dedicated_memory = memory.DedicatedVideoMemorySize;
            }
            let mut registry: D3DKMT_ADAPTERREGISTRYINFO = zeroed();
            if query(adapter.handle, KMTQAITYPE_ADAPTERREGISTRYINFO, &mut registry) {
                adapter.name = from_wide(&registry.AdapterString);
            }
        }
        found.push(adapter);
    }
    found
}

fn temperature(adapter: &Adapter) -> Option<Option<u8>> {
    // SAFETY: estrutura so de numeros; PhysicalAdapterIndex 0 e a primeira GPU.
    let mut data: D3DKMT_ADAPTER_PERFDATA = unsafe { zeroed() };
    let ok = unsafe { query(adapter.handle, KMTQAITYPE_ADAPTERPERFDATA, &mut data) };
    ok.then(|| match data.Temperature {
        0 => None, // comum em graficos integrados
        decidegrees => to_byte(f64::from(decidegrees) / 10.0),
    })
}

/// Uso da GPU: soma os processos de cada motor e fica com o motor mais ocupado.
fn engine_usage<'a>(
    samples: impl IntoIterator<Item = (&'a str, f64)>,
    luid: (u32, u32),
) -> Option<u8> {
    let wanted = format!("luid_0x{:08x}_0x{:08x}_", luid.0, luid.1);
    let mut engines: HashMap<String, f64> = HashMap::new();
    for (instance, value) in samples {
        // Exemplo: pid_4_luid_0x00000000_0x0000D5A1_phys_0_eng_0_engtype_3D
        let instance = instance.to_ascii_lowercase();
        if let Some(start) = instance.find(&wanted) {
            *engines.entry(instance[start..].to_string()).or_default() += value;
        }
    }
    to_byte(engines.into_values().fold(0.0, f64::max).min(100.0))
}

struct Counters {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    buffer: Vec<u64>, // alinhado para PDH_FMT_COUNTERVALUE_ITEM_W
}

impl Counters {
    fn new() -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: ponteiro de saida valido.
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut counters = Self {
            query,
            counter: null_mut(),
            buffer: Vec::new(),
        };
        // O nome em ingles funciona em qualquer idioma do Windows.
        let path = wide(r"\GPU Engine(*)\Utilization Percentage");
        // SAFETY: consulta aberta acima e caminho terminado em zero.
        let added = unsafe {
            PdhAddEnglishCounterW(counters.query, path.as_ptr(), 0, &mut counters.counter)
        };
        if added != 0 {
            return None;
        }
        // SAFETY: primeira amostra; o uso e calculado entre duas coletas.
        unsafe { PdhCollectQueryData(counters.query) };
        Some(counters)
    }

    fn usage(&mut self, luid: (u32, u32)) -> Option<u8> {
        // SAFETY: consulta valida.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let (mut bytes, mut count) = (0u32, 0u32);
        // SAFETY: com tamanho zero o PDH so informa o espaco necessario.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                null_mut(),
            )
        };
        if status != PDH_MORE_DATA {
            return None;
        }
        self.buffer.resize((bytes as usize).div_ceil(8), 0);
        let items = self.buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: o vetor tem pelo menos `bytes` bytes.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                items,
            )
        };
        if status != 0 {
            return None;
        }
        // SAFETY: o PDH escreveu `count` itens; os nomes apontam para o mesmo vetor.
        let samples: Vec<(String, f64)> = unsafe {
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|item| item.FmtValue.CStatus <= 1) // dado valido ou novo
                .map(|item| {
                    let mut length = 0;
                    while *item.szName.add(length) != 0 {
                        length += 1;
                    }
                    let name = std::slice::from_raw_parts(item.szName, length);
                    (
                        String::from_utf16_lossy(name),
                        item.FmtValue.Anonymous.doubleValue,
                    )
                })
                .collect()
        };
        engine_usage(samples.iter().map(|(n, v)| (n.as_str(), *v)), luid)
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: consulta aberta em new, fechada uma vez.
        unsafe { PdhCloseQuery(self.query) };
    }
}

pub struct Gpu {
    wanted: Option<usize>,
    selected: Option<Adapter>,
    counters: Option<Counters>,
}

impl Gpu {
    pub fn new(wanted: Option<usize>) -> Self {
        let mut gpu = Self {
            wanted,
            selected: None,
            counters: Counters::new(),
        };
        gpu.select();
        gpu
    }

    fn select(&mut self) {
        let mut list = adapters();
        let memories: Vec<u64> = list.iter().map(|a| a.dedicated_memory).collect();
        self.selected = choose_gpu(&memories, self.wanted).map(|i| list.swap_remove(i));
    }

    /// (uso, temperatura)
    pub fn read(&mut self) -> (Option<u8>, Option<u8>) {
        if self.selected.is_none() {
            self.select();
        }
        let Some(adapter) = &self.selected else {
            return (None, None);
        };
        let load = self.counters.as_mut().and_then(|c| c.usage(adapter.luid));
        match temperature(adapter) {
            Some(degrees) => (load, degrees),
            None => {
                // O driver pode ter reiniciado: procura de novo na proxima volta.
                self.selected = None;
                (load, None)
            }
        }
    }

    pub fn problem(&self) -> Option<String> {
        if self.selected.is_none() {
            Some("GPU: nenhuma placa com esse numero (veja --listar)".into())
        } else if self.counters.is_none() {
            Some("uso da GPU: contadores do Windows indisponiveis".into())
        } else {
            None
        }
    }

    pub fn description(&self) -> String {
        let chosen = self.selected.as_ref().map(|a| a.luid);
        let lines: Vec<String> = adapters()
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let mark = if Some(a.luid) == chosen { " <- em uso" } else { "" };
                let memory = a.dedicated_memory as f64 / f64::from(1 << 30);
                format!("GPU {i}: {} ({memory:.1} GB dedicados){mark}", a.name)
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
    use super::*;

    #[test]
    fn takes_busiest_engine_of_selected_gpu() {
        let samples = [
            ("pid_1_luid_0x00000000_0x0000D5A1_phys_0_eng_0_engtype_3D", 20.0),
            ("pid_2_luid_0x00000000_0x0000D5A1_phys_0_eng_0_engtype_3D", 15.0),
            ("pid_1_luid_0x00000000_0x0000D5A1_phys_0_eng_1_engtype_Copy", 30.0),
            ("pid_1_luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D", 90.0),
        ];
        assert_eq!(engine_usage(samples, (0, 0xD5A1)), Some(35));
        assert_eq!(engine_usage(samples, (0, 0xBBBB)), Some(0));
    }

    #[test]
    fn caps_usage_at_100() {
        let samples = [("pid_1_luid_0x00000000_0x00000001_phys_0_eng_0", 130.0)];
        assert_eq!(engine_usage(samples, (0, 1)), Some(100));
    }
}
