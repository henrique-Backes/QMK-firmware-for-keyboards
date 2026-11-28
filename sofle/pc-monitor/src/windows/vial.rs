//! Detecta o Vial aberto: ele usa o mesmo canal do teclado.
//!
//! A busca parte das janelas, inclusive as ocultas, que um programa grafico
//! cria ja ao iniciar. Listar todos os processos a cada segundo custava bem
//! mais.

use std::collections::HashMap;

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};

use super::from_wide;

const PROGRAM: &str = "vial.exe"; // programa instalado ou portatil
const WEB_TITLE: &str = "vial web"; // vial.rocks, quando e a aba ativa

pub struct Detector {
    program: String,
    /// Processos com janela ja consultados: numero -> e o programa procurado.
    known: HashMap<u32, bool>,
}

impl Default for Detector {
    fn default() -> Self {
        Self::new(PROGRAM)
    }
}

struct Search<'a> {
    program: &'a str,
    known: &'a HashMap<u32, bool>,
    seen: HashMap<u32, bool>,
    found: bool,
}

impl Detector {
    fn new(program: &str) -> Self {
        Self {
            program: program.to_string(),
            known: HashMap::new(),
        }
    }

    /// Motivo para pausar o envio, se houver.
    pub fn blocker(&mut self, _keyboard: &mut crate::keyboard::Keyboard) -> Option<String> {
        self.is_open().then(|| "o Vial esta aberto".to_string())
    }

    fn is_open(&mut self) -> bool {
        let mut search = Search {
            program: &self.program,
            known: &self.known,
            seen: HashMap::with_capacity(self.known.len()),
            found: false,
        };
        // SAFETY: a funcao so e chamada durante EnumWindows, com `search` vivo.
        unsafe { EnumWindows(Some(check_window), &mut search as *mut Search as LPARAM) };
        let Search { seen, found, .. } = search;
        self.known = seen; // esquece os processos que ja nao tem janela
        found
    }
}

/// Nome do arquivo executavel de um processo.
fn program_name(process: u32) -> Option<String> {
    // SAFETY: o retorno e conferido antes do uso.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) };
    if handle.is_null() {
        return None;
    }
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: `length` informa o tamanho do vetor.
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut length) };
    // SAFETY: fechado uma unica vez.
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        return None;
    }
    let path = from_wide(&path);
    path.rsplit('\\').next().map(str::to_string)
}

fn is_web_title(title: &str) -> bool {
    title.to_lowercase().starts_with(WEB_TITLE)
}

unsafe extern "system" fn check_window(window: HWND, data: LPARAM) -> BOOL {
    let mut title = [0u16; 256];
    let mut process = 0;
    // SAFETY: `data` aponta para o Search de is_open; os tamanhos sao informados.
    unsafe {
        let search = &mut *(data as *mut Search);
        GetWindowThreadProcessId(window, &mut process);
        let (program, known) = (search.program, search.known);
        let is_program = *search.seen.entry(process).or_insert_with(|| {
            known.get(&process).copied().unwrap_or_else(|| {
                program_name(process).is_some_and(|name| name.eq_ignore_ascii_case(program))
            })
        });
        let is_web = !is_program && IsWindowVisible(window) != 0 && {
            GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            is_web_title(&from_wide(&title))
        };
        if is_program || is_web {
            search.found = true;
            return 0; // encerra a busca
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::wide;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};

    #[test]
    fn recognizes_web_title() {
        assert!(is_web_title("Vial Web - Google Chrome"));
        assert!(!is_web_title("Manual do Vial Web"));
    }

    #[test]
    fn finds_program_by_hidden_window() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_str().unwrap();
        let class = wide("STATIC");
        // SAFETY: classe do sistema, janela sem pai, nunca exibida.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!window.is_null());

        let mut detector = Detector::new(name);
        assert!(detector.is_open());
        assert!(detector.is_open()); // resposta vinda da memoria
        assert!(!Detector::new("programa-inexistente.exe").is_open());

        // SAFETY: criada acima por esta thread.
        unsafe { DestroyWindow(window) };
    }
}
