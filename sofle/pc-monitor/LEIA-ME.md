# sofle-monitor

Programa único que envia uso e temperatura de CPU e GPU para a tela do Sofle
RGB. Substitui o `pc_stats.py` e o LibreHardwareMonitor. O firmware é o mesmo
descrito em [`../pc-stats/LEIA-ME.md`](../pc-stats/LEIA-ME.md).

| Sistema | Situação |
|---|---|
| Windows (x86-64) | testado com Ryzen 5 5500X3D e RTX 5060 |
| Linux | **ainda não compilado nem testado**; veja [Linux](#linux) |

## Windows

| Valor | De onde vem | Observação |
|---|---|---|
| Uso da CPU | Windows | |
| Temperatura da CPU | driver [PawnIO](https://pawnio.eu) | precisa de administrador; AMD Ryzen/EPYC e Intel |
| Uso da GPU | contadores "GPU Engine" do Windows | motor mais ocupado |
| Temperatura da GPU | Windows (D3DKMT) | gráficos integrados costumam não informar |

Um valor indisponível aparece como `--`, e o programa informa o motivo.

CPUs Intel e GPUs AMD ou Intel ainda não foram testadas.

## Compilar

Com o [Rust](https://rustup.rs) instalado, nesta pasta:

```powershell
cargo build --release
```

O executável fica em `target\release\sofle-monitor.exe`.

## Temperatura da CPU

1. Instale o driver PawnIO.
2. Baixe o `.zip` da versão mais recente em
   [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules/releases).
3. Copie para a pasta do executável o módulo da sua CPU: `AMDFamily17.bin`
   (AMD) ou `IntelMSR.bin` (Intel).
4. Rode como administrador.

## Usar

| Comando | O que faz |
|---|---|
| `sofle-monitor` | envia ao teclado |
| `sofle-monitor --listar` | mostra a CPU e as GPUs detectadas |
| `sofle-monitor --mostrar` | só mostra as leituras, sem usar o teclado |
| `sofle-monitor --simular` | envia valores fixos |
| `sofle-monitor --gpu 1` | escolhe a GPU (padrão: a de maior memória dedicada) |

Rode **apenas um** programa de envio por vez: pare o `pc_stats.py` antes.

O envio pausa sozinho com o Vial aberto. O programa do Vial é detectado mesmo
minimizado; o vial.rocks, só quando é a aba ativa do navegador.

## Iniciar com o Windows

Em um PowerShell **como administrador**, na pasta do executável e dos módulos:

```powershell
.\sofle-monitor.exe instalar
```

Isso copia os arquivos para `C:\Program Files\SofleMonitor`, cria a tarefa
agendada `SofleMonitor` (no seu login, como administrador) e a inicia. Para usar
outra GPU, acrescente `--gpu N`.

Para remover:

```powershell
.\sofle-monitor.exe desinstalar
```

Se você usava o script em Python, apague também o atalho **Sofle CPU-GPU**
(`Win+R`, `shell:startup`) e desmarque **Run On Windows Startup** no
LibreHardwareMonitor.

## Linux

> Esta versão ainda não foi compilada nem testada em um Linux. Os testes
> automáticos das leituras rodaram no Windows, com arquivos simulados.

| Valor | De onde vem | Observação |
|---|---|---|
| Uso da CPU | `/proc/stat` | |
| Temperatura da CPU | `/sys/class/hwmon` (`k10temp`, `zenpower`, `coretemp`) | sem root |
| GPU NVIDIA | `libnvidia-ml.so.1` (driver proprietário) | |
| GPU AMD | `/sys/class/drm` (`amdgpu`) | |
| GPU Intel | `/sys/class/drm` | uso indisponível; temperatura só em alguns modelos |

### Baixar e compilar

Com o Git, o [Rust](https://rustup.rs) e um compilador C (pacote
`build-essential`, `base-devel` ou equivalente) instalados:

```bash
git clone -b feat/oled-pc-stats https://github.com/henrique-Backes/QMK-firmware-for-keyboards.git
cd QMK-firmware-for-keyboards/sofle/pc-monitor
cargo build --release
```

Os comandos seguintes são executados nessa pasta (`sofle/pc-monitor`). Se a
compilação falhar, guarde a mensagem de erro completa.

### Conferir as leituras

```bash
cargo test
./target/release/sofle-monitor --listar
./target/release/sofle-monitor --mostrar
```

`--mostrar` não usa o teclado; encerre com `Ctrl+C`.

### Permitir o acesso ao teclado

Uma única vez, com root (o Vial também precisa dessa permissão):

```bash
sudo cp 60-sofle-monitor.rules /etc/udev/rules.d/
sudo udevadm control --reload
sudo udevadm trigger
```

Depois, com o teclado no USB:

```bash
./target/release/sofle-monitor
```

### Iniciar com o sistema

Sem `sudo`:

```bash
./target/release/sofle-monitor instalar
journalctl --user -u sofle-monitor -f
```

O programa é copiado para `~/.local/bin` e roda como serviço de usuário do
systemd (necessário para o `instalar`). Para ver o estado ou reiniciar:

```bash
systemctl --user status sofle-monitor
systemctl --user restart sofle-monitor
```

### Atualizar

Na pasta `sofle/pc-monitor`:

```bash
git pull
cargo build --release
./target/release/sofle-monitor instalar
```

### Remover

```bash
~/.local/bin/sofle-monitor desinstalar
sudo rm /etc/udev/rules.d/60-sofle-monitor.rules
```

O segundo comando retira a permissão do teclado; mantenha a regra se usar o
Vial.

### Pausa do Vial

O envio pausa se houver um processo do Vial ou **outro programa seu com o
teclado aberto**, como um navegador conectado no vial.rocks. A mensagem informa
qual é o programa.

### Roteiro de teste

1. `--listar` mostra a CPU e a GPU certas, sem avisos inesperados.
2. `--mostrar` mostra valores próximos aos de `sensors` e do `nvidia-smi`.
3. Sem opções, os valores aparecem na tela do teclado.
4. Abrir o Vial: a tela volta ao logo; fechar: os valores voltam.
5. `instalar`, reiniciar a sessão e conferir a tela.
