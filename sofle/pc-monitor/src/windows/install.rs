//! Inicio automatico por tarefa agendada com privilegio de administrador.
//!
//! O programa e copiado para "Arquivos de Programas" para que um programa
//! comum nao consiga troca-lo e ganhar esse privilegio.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use crate::say;

const TASK: &str = "SofleMonitor";
const MODULES: [&str; 2] = ["AMDFamily17.bin", "IntelMSR.bin"];

fn variable(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("variavel {name} ausente"))
}

fn install_dir() -> Result<PathBuf, String> {
    Ok(PathBuf::from(variable("ProgramFiles")?).join(TASK))
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    let program = PathBuf::from(variable("SystemRoot")?).join(r"System32\schtasks.exe");
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("falha ao executar o schtasks: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn describe(error: std::io::Error) -> String {
    if error.kind() == ErrorKind::PermissionDenied {
        "abra o PowerShell como administrador e repita".into()
    } else {
        error.to_string()
    }
}

/// Copia sobre o executavel, esperando o processo encerrado liberar o arquivo.
fn replace(source: &Path, destination: &Path) -> std::io::Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    for _ in 0..50 {
        match fs::copy(source, destination) {
            Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
                sleep(Duration::from_millis(100));
            }
            result => return result.map(drop),
        }
    }
    fs::copy(source, destination).map(drop)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn task_xml(user: &str, program: &str, arguments: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Envia CPU e GPU para a tela do Sofle RGB.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{program}</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        user = escape(user),
        program = escape(program),
        arguments = escape(arguments),
    )
}

pub fn install(gpu: Option<usize>) -> Result<(), String> {
    let source = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = install_dir()?;
    let program = folder.join("sofle-monitor.exe");
    fs::create_dir_all(&folder).map_err(describe)?;

    if source != program {
        let _ = schtasks(&["/End", "/TN", TASK]); // libera o arquivo em uso
        replace(&source, &program).map_err(describe)?;
        for module in MODULES {
            let from = source.with_file_name(module);
            if from.exists() {
                fs::copy(from, folder.join(module)).map_err(describe)?;
            }
        }
    }

    let user = format!("{}\\{}", variable("USERDOMAIN")?, variable("USERNAME")?);
    let mut arguments = "--segundo-plano".to_string();
    if let Some(index) = gpu {
        arguments.push_str(&format!(" --gpu {index}"));
    }
    let xml = task_xml(&user, &program.to_string_lossy(), &arguments);
    let bytes: Vec<u8> = std::iter::once(0xFEFF)
        .chain(xml.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let file = folder.join("tarefa.xml");
    fs::write(&file, bytes).map_err(describe)?;
    let created = schtasks(&["/Create", "/TN", TASK, "/XML", &file.to_string_lossy(), "/F"]);
    let _ = fs::remove_file(&file);
    created.map_err(|e| format!("nao foi possivel criar a tarefa (rode como administrador): {e}"))?;
    schtasks(&["/Run", "/TN", TASK])?;

    say(&format!(
        "Instalado em {} e iniciado. Abrira junto com o Windows.",
        folder.display()
    ));
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let _ = schtasks(&["/End", "/TN", TASK]);
    schtasks(&["/Delete", "/TN", TASK, "/F"])
        .map_err(|e| format!("nao foi possivel remover a tarefa (rode como administrador): {e}"))?;

    let folder = install_dir()?;
    for name in MODULES.iter().chain(&["sofle-monitor.exe"]) {
        match fs::remove_file(folder.join(name)) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                say(&format!("Apague manualmente {}: {e}", folder.join(name).display()));
            }
            _ => {}
        }
    }
    let _ = fs::remove_dir(&folder); // so remove se estiver vazia
    say("Inicio automatico removido.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_task_values() {
        let xml = task_xml("PC\\Ana & Bia", r"C:\Program Files\x.exe", "--segundo-plano");
        assert!(xml.contains("<UserId>PC\\Ana &amp; Bia</UserId>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    }
}
