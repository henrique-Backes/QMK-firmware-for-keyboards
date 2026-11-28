//! Envia uso e temperatura de CPU/GPU para a tela do Sofle RGB (PandaKB).

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("sistema sem suporte: use Windows ou Linux");

mod keyboard;
// Nos testes do Windows, as leituras do Linux rodam com arquivos simulados.
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux;
mod stats;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
use windows as platform;

use std::io::Write;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

use stats::Stats;

const HELP: &str = "sofle-monitor: CPU e GPU na tela do Sofle RGB

Uso:
  sofle-monitor                 envia ao teclado
  sofle-monitor --mostrar       so mostra as leituras, sem usar o teclado
  sofle-monitor --simular       envia valores fixos
  sofle-monitor --listar        mostra a CPU e as GPUs detectadas
  sofle-monitor --gpu N         usa a GPU de numero N (veja --listar)
  sofle-monitor instalar        inicia junto com o sistema
  sofle-monitor desinstalar     remove a inicializacao

No Windows, instalar e desinstalar pedem administrador; no Linux, rode sem sudo.
O envio pausa sozinho enquanto o Vial estiver aberto.";

// O firmware volta ao logo apos 5 s sem dados.
const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Default, PartialEq)]
struct Options {
    show_only: bool,
    simulate: bool,
    list: bool,
    background: bool,
    gpu: Option<usize>,
    command: Option<Command>,
}

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Install,
    Uninstall,
}

fn parse_options(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mostrar" => options.show_only = true,
            "--simular" => options.simulate = true,
            "--listar" => options.list = true,
            "--segundo-plano" => options.background = true,
            "--gpu" => {
                let value = args.next().ok_or("--gpu precisa de um numero")?;
                let index = value.parse().map_err(|_| format!("GPU invalida: {value}"))?;
                options.gpu = Some(index);
            }
            "instalar" => options.command = Some(Command::Install),
            "desinstalar" => options.command = Some(Command::Uninstall),
            "-h" | "--help" | "--ajuda" => options.command = Some(Command::Help),
            other => return Err(format!("opcao desconhecida: {other}")),
        }
    }
    Ok(options)
}

/// Como println!, mas sem encerrar o programa quando nao ha console.
fn say(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn main() -> ExitCode {
    let options = match parse_options(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            say(&format!("{error}\n\n{HELP}"));
            return ExitCode::FAILURE;
        }
    };

    let result = match options.command {
        Some(Command::Help) => {
            say(HELP);
            Ok(())
        }
        Some(Command::Install) => platform::install::install(options.gpu),
        Some(Command::Uninstall) => platform::install::uninstall(),
        None => run(&options),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            say(&format!("Erro: {error}"));
            ExitCode::FAILURE
        }
    }
}

fn run(options: &Options) -> Result<(), String> {
    if options.background {
        platform::hide_console();
    }

    let mut sensors = platform::Sensors::new(options.gpu);
    if options.list {
        say(&sensors.description());
        return Ok(());
    }
    for warning in sensors.warnings() {
        say(&format!("Aviso: {warning}"));
    }

    let mut keyboard = keyboard::Keyboard::new()?;
    let mut vial = platform::vial::Detector::default();
    let mut last = String::new();
    loop {
        sleep(INTERVAL);

        let blocker = if options.show_only {
            None
        } else {
            vial.blocker(&mut keyboard)
        };
        let message = if let Some(reason) = blocker {
            keyboard.close(); // libera o teclado para o Vial
            format!("Pausado: {reason}")
        } else {
            let stats = if options.simulate {
                Stats::SIMULATED
            } else {
                sensors.read()
            };
            let sent = if options.show_only {
                Ok(())
            } else {
                keyboard.send(&stats)
            };
            match sent {
                Ok(()) => stats.to_string(),
                Err(error) => format!("Erro: {error}"),
            }
        };

        if message != last {
            say(&message);
            last = message;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        parse_options(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn reads_options() {
        let options = parse(&["--mostrar", "--gpu", "1"]).unwrap();
        assert!(options.show_only);
        assert_eq!(options.gpu, Some(1));
        assert_eq!(parse(&["instalar"]).unwrap().command, Some(Command::Install));
    }

    #[test]
    fn rejects_bad_options() {
        assert!(parse(&["--gpu"]).is_err());
        assert!(parse(&["--gpu", "x"]).is_err());
        assert!(parse(&["--nada"]).is_err());
    }
}
