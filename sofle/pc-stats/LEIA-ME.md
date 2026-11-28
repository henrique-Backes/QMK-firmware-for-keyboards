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

## 1. Compilar o firmware

Copie `sofle/sofle` para `vial-qmk/keyboards/pandakb/sofle` e, no QMK MSYS:

```bash
make pandakb/sofle:vial
```

Grave o `.uf2` gerado **nos dois lados** (dois toques no reset e copie para o
drive `RPI-RP2`). O arquivo `sofle/pandakb_sofle_RGB_vial.uf2` deste
repositório é o original e **não** inclui esta função.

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

Feche o Vial enquanto o script estiver rodando.

## 3. Se algo falhar

| Sintoma | O que fazer |
|---|---|
| `Erro: <urlopen error ...>` | ative o servidor web do LibreHardwareMonitor |
| Temperatura da CPU `--` | rode o monitor como administrador |
| `teclado nao encontrado` | confira o cabo USB |
| `firmware nao reconheceu o comando` | grave o firmware novo no lado do USB |
| PC mostra valores, tela mostra o logo | grave os dois lados e conecte o TRRS (com o USB desligado) |
