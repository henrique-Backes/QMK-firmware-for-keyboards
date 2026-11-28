//! Biblioteca do driver proprietario da NVIDIA, carregada so se existir.

use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::mem::transmute_copy;

use crate::stats::to_byte;

pub type Device = *mut c_void;

const SUCCESS: c_int = 0;
const TEMPERATURE_GPU: c_uint = 0;

#[repr(C)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}

pub struct Nvml {
    count: unsafe extern "C" fn(*mut c_uint) -> c_int,
    handle: unsafe extern "C" fn(c_uint, *mut Device) -> c_int,
    name: unsafe extern "C" fn(Device, *mut c_char, c_uint) -> c_int,
    memory: unsafe extern "C" fn(Device, *mut Memory) -> c_int,
    utilization: unsafe extern "C" fn(Device, *mut Utilization) -> c_int,
    temperature: unsafe extern "C" fn(Device, c_uint, *mut c_uint) -> c_int,
}

/// # Safety
/// `T` precisa ser o tipo de ponteiro de funcao correspondente ao simbolo.
unsafe fn symbol<T: Copy>(library: *mut c_void, name: &CStr) -> Option<T> {
    let address = unsafe { libc::dlsym(library, name.as_ptr()) };
    (!address.is_null()).then(|| unsafe { transmute_copy::<*mut c_void, T>(&address) })
}

impl Nvml {
    /// A biblioteca fica carregada ate o fim do programa.
    pub fn load() -> Option<Self> {
        // SAFETY: nomes terminados em zero; as assinaturas seguem o nvml.h.
        unsafe {
            let library = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW);
            if library.is_null() {
                return None;
            }
            let init: unsafe extern "C" fn() -> c_int = symbol(library, c"nvmlInit_v2")?;
            let nvml = Self {
                count: symbol(library, c"nvmlDeviceGetCount_v2")?,
                handle: symbol(library, c"nvmlDeviceGetHandleByIndex_v2")?,
                name: symbol(library, c"nvmlDeviceGetName")?,
                memory: symbol(library, c"nvmlDeviceGetMemoryInfo")?,
                utilization: symbol(library, c"nvmlDeviceGetUtilizationRates")?,
                temperature: symbol(library, c"nvmlDeviceGetTemperature")?,
            };
            (init() == SUCCESS).then_some(nvml)
        }
    }

    /// (identificador, nome, memoria dedicada) de cada placa.
    pub fn devices(&self) -> Vec<(Device, String, u64)> {
        let mut count = 0;
        // SAFETY: ponteiro de saida valido.
        if unsafe { (self.count)(&mut count) } != SUCCESS {
            return Vec::new();
        }
        (0..count)
            .filter_map(|index| {
                let mut device = std::ptr::null_mut();
                // SAFETY: ponteiro de saida valido.
                if unsafe { (self.handle)(index, &mut device) } != SUCCESS {
                    return None;
                }
                let mut name = [0 as c_char; 96];
                let mut memory = Memory {
                    total: 0,
                    free: 0,
                    used: 0,
                };
                // SAFETY: o tamanho do vetor e informado; estruturas locais.
                let name = unsafe {
                    (self.memory)(device, &mut memory);
                    if (self.name)(device, name.as_mut_ptr(), name.len() as c_uint) == SUCCESS {
                        CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned()
                    } else {
                        "NVIDIA".to_string()
                    }
                };
                Some((device, name, memory.total))
            })
            .collect()
    }

    pub fn usage(&self, device: Device) -> Option<u8> {
        let mut rates = Utilization { gpu: 0, memory: 0 };
        // SAFETY: identificador devolvido pela propria biblioteca.
        let ok = unsafe { (self.utilization)(device, &mut rates) } == SUCCESS;
        ok.then(|| to_byte(f64::from(rates.gpu))).flatten()
    }

    pub fn temperature(&self, device: Device) -> Option<u8> {
        let mut degrees = 0;
        // SAFETY: identificador devolvido pela propria biblioteca.
        let ok = unsafe { (self.temperature)(device, TEMPERATURE_GPU, &mut degrees) } == SUCCESS;
        ok.then(|| to_byte(f64::from(degrees))).flatten()
    }
}
