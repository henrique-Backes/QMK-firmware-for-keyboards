//! Comunicacao Raw HID com a metade ligada ao USB.

use hidapi::{DeviceInfo, HidApi, HidDevice};

use crate::stats::{Stats, COMMAND, PACKET};

const VID: u16 = 0xFC32; // info.json do firmware da PandaKB
const PID: u16 = 0x0287;
const USAGE_PAGE: u16 = 0xFF60; // interface Raw HID do QMK/Vial
const USAGE: u16 = 0x61;

const OPEN_HINT: &str = if cfg!(target_os = "linux") {
    " (instale a regra udev; veja o LEIA-ME)"
} else {
    ""
};

pub struct Keyboard {
    api: HidApi,
    device: Option<HidDevice>,
    /// Ultimo caminho encontrado (/dev/hidrawN), para saber quem o usa.
    #[cfg(target_os = "linux")]
    path: Option<String>,
}

impl Keyboard {
    pub fn new() -> Result<Self, String> {
        // So procura o teclado quando precisa, sem listar tudo ao iniciar.
        HidApi::disable_device_discovery();
        let api = HidApi::new().map_err(|e| format!("HID indisponivel: {e}"))?;
        Ok(Self {
            api,
            device: None,
            #[cfg(target_os = "linux")]
            path: None,
        })
    }

    pub fn close(&mut self) {
        self.device = None;
    }

    #[cfg(target_os = "linux")]
    pub fn path(&mut self) -> Option<String> {
        let exists = |path: &String| std::path::Path::new(path).exists();
        if !self.path.as_ref().is_some_and(exists) {
            self.refresh().ok()?;
            self.path = self
                .raw_hid()
                .and_then(|d| d.path().to_str().ok())
                .map(str::to_string);
        }
        self.path.clone()
    }

    pub fn send(&mut self, stats: &Stats) -> Result<(), String> {
        if self.device.is_none() {
            self.device = Some(self.open()?);
        }
        let result = self.exchange(stats);
        if result.is_err() {
            self.close(); // reabre na proxima volta (cabo solto, firmware trocado)
            #[cfg(target_os = "linux")]
            {
                self.path = None;
            }
        }
        result
    }

    fn refresh(&mut self) -> Result<(), String> {
        self.api
            .reset_devices()
            .and_then(|()| self.api.add_devices(VID, PID))
            .map_err(|e| format!("falha ao procurar o teclado: {e}"))
    }

    fn raw_hid(&self) -> Option<&DeviceInfo> {
        self.api
            .device_list()
            .find(|d| d.usage_page() == USAGE_PAGE && d.usage() == USAGE)
    }

    fn open(&mut self) -> Result<HidDevice, String> {
        self.refresh()?;
        self.raw_hid()
            .ok_or("teclado nao encontrado (confira o cabo USB)")?
            .open_device(&self.api)
            .map_err(|e| format!("falha ao abrir o teclado: {e}{OPEN_HINT}"))
    }

    fn exchange(&self, stats: &Stats) -> Result<(), String> {
        let device = self.device.as_ref().ok_or("teclado fechado")?;
        device
            .write(&stats.report())
            .map_err(|e| format!("falha ao enviar ao teclado: {e}"))?;
        let mut reply = [0u8; PACKET];
        let read = device
            .read_timeout(&mut reply, 500)
            .map_err(|e| format!("falha ao ler o teclado: {e}"))?;
        if read == 0 {
            return Err("o teclado nao respondeu".into());
        }
        if reply[0] != COMMAND {
            return Err("o firmware nao reconheceu o comando (grave o firmware novo)".into());
        }
        Ok(())
    }
}
