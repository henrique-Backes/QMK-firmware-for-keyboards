# CPU e GPU na tela do Sofle RGB (lado sem USB)

O lado sem USB mostra uso e temperatura de CPU e GPU. Sem dados por
5 segundos, volta a mostrar o logo.

```
PC -> (Raw HID) -> metade no USB -> (split) -> metade sem USB -> OLED
```

Alterações no firmware, em `sofle/sofle/keymaps/vial/`:

| Arquivo | Alteração |
|---|---|
| `pc_stats.c` | novo: recebe, repassa e desenha os valores |
| `config.h` | registra `USER_SYNC_PC_STATS` |
| `keymap.c` | inclui `pc_stats.c` |
| `oled.c` | mostra os valores no lugar do logo |

Em `sofle/sofle/config.h`, os pinos dos encoders passaram a usar os nomes
`ENCODER_A_PINS` / `ENCODER_B_PINS` (os pinos são os mesmos).

## 1. Obter o firmware

### Pelo Releases (mais fácil)

Na página **Releases** do repositório, baixe o `.uf2` da versão mais recente.

A cada envio que altera `sofle/sofle/` ou o próprio fluxo, **Compilar Sofle
RGB** gera o firmware e publica uma nova versão (marcada como *pre-release*).

### No seu computador

Use o vial-qmk no commit `760225f515adac357719f81b7672582df57866a0`
(fevereiro de 2025). A versão atual não compila este código. Copie
`sofle/sofle` para `vial-qmk/keyboards/pandakb/sofle` e, no QMK MSYS, dentro da
pasta `vial-qmk`:

```bash
git checkout 760225f515adac357719f81b7672582df57866a0
make git-submodule
make pandakb/sofle:vial
```

### Gravar

Antes, salve seu layout no Vial (**File > Save current layout**): um firmware
novo pode voltar as teclas ao padrão.

Grave o `.uf2` **nos dois lados** (dois toques no reset e copie para o drive
`RPI-RP2`). O arquivo `sofle/pandakb_sofle_RGB_vial.uf2` deste repositório é o
original, **não** inclui esta função e serve para voltar atrás.

## 2. Preparar o PC

1. Abra o [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) como administrador.
2. Ative **Options > Remote Web Server > Run** (porta 8085).
3. No PowerShell, na raiz deste repositório:

```powershell
pip install hidapi
```

```powershell
python sofle\pc-stats\pc_stats.py --mostrar
```

```powershell
python sofle\pc-stats\pc_stats.py
```

`--mostrar` só exibe as leituras, sem usar o teclado. `--simular` envia valores
fixos, sem precisar do LibreHardwareMonitor.

O envio pausa sozinho enquanto o Vial estiver aberto (a tela volta ao logo) e
retorna quando ele é fechado. O programa do Vial é detectado mesmo minimizado.
Já o [vial.rocks](https://vial.rocks) só é detectado quando é a aba ativa do
navegador: mantenha a aba na frente enquanto edita e feche-a ao terminar.

## 3. Se algo falhar

| Sintoma | O que fazer |
|---|---|
| `servidor web ... nao respondeu` | marque **Options > Remote Web Server > Run** e deixe o monitor aberto |
| A tela mostra só o logo | o `pc_stats.py` precisa estar rodando, além do monitor, e o Vial fechado |
| Temperatura da CPU `--` | rode o monitor como administrador |
| `teclado nao encontrado` | confira o cabo USB |
| `firmware nao reconheceu o comando` | grave o firmware novo no lado do USB |
| PC mostra valores, tela mostra o logo | grave os dois lados e conecte o TRRS (com o USB desligado) |
