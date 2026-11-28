//! Acesso minimo ao driver PawnIO (precisa de administrador).
//!
//! Os modulos .bin sao assinados pelo projeto PawnIO.Modules e ficam na mesma
//! pasta do executavel; o driver recusa modulos sem assinatura.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, GENERIC_READ,
    GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use super::wide;

const DEVICE_TYPE: u32 = 41394 << 16;
const LOAD_BINARY: u32 = DEVICE_TYPE | (0x821 << 2);
const EXECUTE: u32 = DEVICE_TYPE | (0x841 << 2);
const NAME_LENGTH: usize = 32;

pub struct PawnIo(HANDLE);

impl PawnIo {
    pub fn load(module: &str) -> Result<Self, String> {
        let path = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name(module);
        let binary = std::fs::read(&path)
            .map_err(|_| format!("falta o modulo {module} na pasta do programa"))?;

        let device = wide(r"\\?\GLOBALROOT\Device\PawnIO");
        // SAFETY: nome terminado em zero; os demais ponteiros sao opcionais.
        let handle = unsafe {
            CreateFileW(
                device.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            // SAFETY: consulta o erro da chamada anterior.
            return Err(match unsafe { GetLastError() } {
                ERROR_ACCESS_DENIED => "rode como administrador".into(),
                ERROR_FILE_NOT_FOUND => "o driver PawnIO nao esta instalado".into(),
                code => format!("nao foi possivel abrir o PawnIO (erro {code})"),
            });
        }

        let driver = Self(handle);
        if driver.control(LOAD_BINARY, &binary, &mut []).is_none() {
            // SAFETY: consulta o erro da chamada anterior.
            let code = unsafe { GetLastError() };
            return Err(format!("o PawnIO recusou o modulo {module} (erro {code})"));
        }
        Ok(driver)
    }

    /// Chama uma funcao do modulo com um argumento e um resultado de 64 bits.
    pub fn execute(&self, function: &str, argument: u64) -> Option<u64> {
        let mut input = [0u8; NAME_LENGTH + 8];
        let length = function.len().min(NAME_LENGTH - 1);
        input[..length].copy_from_slice(&function.as_bytes()[..length]);
        input[NAME_LENGTH..].copy_from_slice(&argument.to_le_bytes());

        let mut output = [0u8; 8];
        let read = self.control(EXECUTE, &input, &mut output)?;
        (read == output.len()).then(|| u64::from_le_bytes(output))
    }

    fn control(&self, code: u32, input: &[u8], output: &mut [u8]) -> Option<usize> {
        let mut read = 0u32;
        // SAFETY: ponteiros e tamanhos vem das proprias fatias.
        let ok = unsafe {
            DeviceIoControl(
                self.0,
                code,
                input.as_ptr().cast(),
                input.len() as u32,
                output.as_mut_ptr().cast(),
                output.len() as u32,
                &mut read,
                null_mut(),
            )
        };
        (ok != 0).then_some(read as usize)
    }
}

impl Drop for PawnIo {
    fn drop(&mut self) {
        // SAFETY: identificador valido, fechado uma unica vez.
        unsafe { CloseHandle(self.0) };
    }
}
