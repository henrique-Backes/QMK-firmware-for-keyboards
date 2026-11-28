//! Inicio automatico como servico de usuario do systemd, sem root.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::say;

const SERVICE: &str = "sofle-monitor.service";
/// Instalada pelo usuario (com sudo) para abrir o teclado sem root.
const RULE_FILE: &str = "/etc/udev/rules.d/60-sofle-monitor.rules";
const RULE: &str = include_str!("../../60-sofle-monitor.rules");

struct Paths {
    program: PathBuf,
    unit: PathBuf,
}

fn paths() -> Result<Paths, String> {
    if std::env::var_os("SUDO_USER").is_some() {
        return Err("rode sem sudo: o servico pertence ao seu usuario".into());
    }
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("variavel HOME ausente")?);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map_or_else(|| home.join(".config"), PathBuf::from);
    Ok(Paths {
        program: home.join(".local/bin/sofle-monitor"),
        unit: config.join("systemd/user").join(SERVICE),
    })
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn unit(program: &str, gpu: Option<usize>) -> String {
    let mut command = quote(&program.replace('%', "%%"));
    if let Some(index) = gpu {
        command.push_str(&format!(" --gpu {index}"));
    }
    format!(
        "[Unit]
Description=CPU e GPU na tela do Sofle RGB

[Service]
ExecStart={command}
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
"
    )
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let status = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .status()
        .map_err(|e| format!("falha ao executar o systemctl: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("systemctl --user {} falhou", args.join(" ")))
    }
}

/// Apaga o arquivo; nao existir nao e erro.
fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("{}: {e}", path.display())),
        _ => Ok(()),
    }
}

fn write(path: &Path, content: &str) -> Result<(), String> {
    let folder = path.parent().ok_or("caminho sem pasta")?;
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(path, content))
        .map_err(|e| format!("{}: {e}", path.display()))
}

pub fn install(gpu: Option<usize>) -> Result<(), String> {
    let paths = paths()?;
    let source = std::env::current_exe().map_err(|e| e.to_string())?;
    if source != paths.program {
        // Apagar antes evita o erro "arquivo em uso" com o servico rodando.
        remove(&paths.program)?;
        let folder = paths.program.parent().ok_or("caminho sem pasta")?;
        fs::create_dir_all(folder)
            .and_then(|()| fs::copy(&source, &paths.program))
            .map_err(|e| format!("{}: {e}", paths.program.display()))?;
    }
    write(&paths.unit, &unit(&paths.program.to_string_lossy(), gpu))?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", SERVICE])?;
    systemctl(&["restart", SERVICE])?;

    say("Servico instalado e iniciado. Acompanhe com:");
    say("  journalctl --user -u sofle-monitor -f");
    if !Path::new(RULE_FILE).exists() {
        say(&format!(
            "\nFalta a permissao para o teclado. Como root, crie {RULE_FILE} com:\n\n{RULE}"
        ));
        say("Depois rode: sudo udevadm control --reload && sudo udevadm trigger");
    }
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let paths = paths()?;
    // Falha se o servico nao existir; a remocao dos arquivos segue.
    let _ = systemctl(&["disable", "--now", SERVICE]);
    remove(&paths.unit)?;
    remove(&paths.program)?;
    systemctl(&["daemon-reload"])?;
    say("Inicio automatico removido.");
    if Path::new(RULE_FILE).exists() {
        say(&format!("Para remover a permissao: sudo rm {RULE_FILE}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_unit() {
        let text = unit("/home/ana maria/50%/sofle-monitor", Some(1));
        assert!(text.contains("ExecStart=\"/home/ana maria/50%%/sofle-monitor\" --gpu 1\n"));
        assert!(text.contains("WantedBy=default.target"));
    }

    #[test]
    fn rule_targets_this_keyboard() {
        assert!(RULE.contains("\"fc32\"") && RULE.contains("\"0287\""));
    }
}
