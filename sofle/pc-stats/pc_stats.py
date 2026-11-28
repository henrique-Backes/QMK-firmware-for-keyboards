"""Envia uso e temperatura de CPU/GPU para o Sofle RGB (PandaKB) via Raw HID.

Requisitos:
  - LibreHardwareMonitor aberto, com Options > Remote Web Server > Run
  - pip install hidapi

Uso:
  python pc_stats.py             envia ao teclado
  python pc_stats.py --mostrar   so mostra os valores lidos (sem teclado)
  python pc_stats.py --simular   envia valores fixos (sem LibreHardwareMonitor)

O envio pausa sozinho enquanto o Vial estiver aberto, porque os dois usam o
mesmo canal do teclado.
"""

import argparse
import ctypes
import http.client
import json
import re
import socket
import sys
import time
import urllib.request
from ctypes import wintypes

PORT = 8085
VID, PID = 0xFC32, 0x0287            # info.json do firmware da PandaKB
USAGE_PAGE, USAGE = 0xFF60, 0x61     # interface Raw HID do QMK/Vial
CMD = 0xA0
NA = 0xFF
PACKET = 32
INTERVAL = 1.0
VIAL_PROCESS = "vial.exe"            # programa do Vial (instalado ou portatil)
VIAL_WEB_TITLE = "vial web"          # vial.rocks, quando e a aba ativa

CPU_HW = ("/amdcpu/", "/intelcpu/")
GPU_HW = ("/gpu-nvidia/", "/gpu-amd/", "/gpu-intel")  # ordem de preferencia


def walk(node):
    """Percorre a arvore do data.json devolvendo apenas os sensores."""
    if "SensorId" in node:
        yield node
    for child in node.get("Children", []):
        yield from walk(child)


def number(sensor):
    """Valor numerico do sensor; aceita virgula decimal (Windows em pt-BR)."""
    for key in ("RawValue", "Value"):
        match = re.search(r"-?\d+(?:[.,]\d+)?", str(sensor.get(key, "")))
        if match:
            return float(match.group().replace(",", "."))
    return None


def pick(sensors, kind, names):
    """Primeiro sensor do tipo pedido, respeitando a ordem de nomes preferidos."""
    found = [s for s in sensors if s.get("Type") == kind and number(s) is not None]
    for name in names:
        for sensor in found:
            if sensor.get("Text") == name:
                return number(sensor)
    return number(found[0]) if found else None


def to_byte(value):
    return NA if value is None else max(0, min(254, int(value + 0.5)))


def parse(tree):
    sensors = list(walk(tree))
    cpu = [s for s in sensors if s["SensorId"].startswith(CPU_HW)]

    gpu = []
    for prefix in GPU_HW:
        matches = [s for s in sensors if s["SensorId"].startswith(prefix)]
        if matches:
            first = matches[0]["SensorId"].split("/")[:3]  # so a primeira placa
            gpu = [s for s in matches if s["SensorId"].split("/")[:3] == first]
            break

    cpu_temp = pick(cpu, "Temperature", ("CPU Package", "Core (Tctl/Tdie)", "Core Average"))
    # Sem permissao de administrador a temperatura costuma vir zerada.
    if cpu_temp == 0:
        cpu_temp = None

    return [
        to_byte(pick(cpu, "Load", ("CPU Total",))),
        to_byte(cpu_temp),
        to_byte(pick(gpu, "Load", ("GPU Core", "D3D 3D"))),
        to_byte(pick(gpu, "Temperature", ("GPU Core",))),
    ]


def read_stats(url):
    with urllib.request.urlopen(url, timeout=3) as response:
        return parse(json.load(response))


def candidate_urls():
    """O servidor pode estar em 127.0.0.1 ou no IP da rede, conforme a opcao do monitor."""
    hosts = ["127.0.0.1", "localhost"]
    try:
        hosts += socket.gethostbyname_ex(socket.gethostname())[2]
    except OSError:
        pass
    return [f"http://{host}:{PORT}/data.json" for host in dict.fromkeys(hosts)]


def find_stats(urls):
    """Devolve (endereco, valores) do primeiro endereco que responder."""
    errors = []
    for url in urls:
        try:
            return url, read_stats(url)
        except (OSError, ValueError, http.client.HTTPException) as error:
            errors.append(error)
    raise OSError(
        f"o servidor web do LibreHardwareMonitor nao respondeu ({errors[-1]}). "
        "Confira se Options > Remote Web Server > Run esta marcado"
    )


def describe(values):
    cpu_load, cpu_temp, gpu_load, gpu_temp = ("--" if v == NA else v for v in values)
    return f"CPU {cpu_load}% {cpu_temp}C | GPU {gpu_load}% {gpu_temp}C"


def process_names():
    """Nomes, em minusculas, dos programas em execucao (Windows)."""

    class Entry(ctypes.Structure):  # PROCESSENTRY32W
        _fields_ = [
            ("dwSize", wintypes.DWORD),
            ("cntUsage", wintypes.DWORD),
            ("th32ProcessID", wintypes.DWORD),
            ("th32DefaultHeapID", ctypes.c_size_t),
            ("th32ModuleID", wintypes.DWORD),
            ("cntThreads", wintypes.DWORD),
            ("th32ParentProcessID", wintypes.DWORD),
            ("pcPriClassBase", wintypes.LONG),
            ("dwFlags", wintypes.DWORD),
            ("szExeFile", wintypes.WCHAR * 260),
        ]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateToolhelp32Snapshot.argtypes = (wintypes.DWORD, wintypes.DWORD)
    kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    for function in (kernel32.Process32FirstW, kernel32.Process32NextW):
        function.argtypes = (wintypes.HANDLE, ctypes.POINTER(Entry))
    kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)

    snapshot = kernel32.CreateToolhelp32Snapshot(2, 0)  # TH32CS_SNAPPROCESS
    if snapshot == wintypes.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        entry = Entry(dwSize=ctypes.sizeof(Entry))
        found = kernel32.Process32FirstW(snapshot, ctypes.byref(entry))
        names = []
        while found:
            names.append(entry.szExeFile.lower())
            found = kernel32.Process32NextW(snapshot, ctypes.byref(entry))
        return names
    finally:
        kernel32.CloseHandle(snapshot)


def window_titles():
    """Titulos, em minusculas, das janelas visiveis (Windows)."""
    user32 = ctypes.WinDLL("user32")
    callback_type = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    user32.EnumWindows.argtypes = (callback_type, wintypes.LPARAM)
    user32.IsWindowVisible.argtypes = (wintypes.HWND,)
    user32.GetWindowTextW.argtypes = (wintypes.HWND, wintypes.LPWSTR, ctypes.c_int)
    titles = []

    def collect(window, _):
        if user32.IsWindowVisible(window):
            text = ctypes.create_unicode_buffer(256)
            user32.GetWindowTextW(window, text, len(text))
            titles.append(text.value.lower())
        return True  # continua para a proxima janela

    user32.EnumWindows(callback_type(collect), 0)
    return titles


def vial_open():
    if sys.platform != "win32":
        return False
    return VIAL_PROCESS in process_names() or any(
        title.startswith(VIAL_WEB_TITLE) for title in window_titles()
    )


def open_keyboard(hid):
    for info in hid.enumerate(VID, PID):
        if info["usage_page"] == USAGE_PAGE and info["usage"] == USAGE:
            device = hid.device()
            device.open_path(info["path"])
            return device
    raise OSError("teclado nao encontrado (confira o cabo USB)")


def send(device, values):
    payload = bytes([CMD, *values]).ljust(PACKET, b"\0")
    if device.write(b"\0" + payload) < 0:   # byte 0 = report ID
        raise OSError("falha ao enviar ao teclado")
    reply = device.read(PACKET, 500)
    if not reply:
        raise OSError("o teclado nao respondeu")
    if reply[0] != CMD:
        raise OSError("o firmware nao reconheceu o comando (grave o firmware novo)")


def main():
    parser = argparse.ArgumentParser(description="CPU/GPU na tela do Sofle")
    parser.add_argument("--mostrar", action="store_true", help="so mostra os valores")
    parser.add_argument("--simular", action="store_true", help="envia valores fixos")
    parser.add_argument("--url", help="endereco do data.json (padrao: procura na porta 8085)")
    args = parser.parse_args()

    hid = None
    if not args.mostrar:
        try:
            import hid
        except ImportError:
            sys.exit("Falta a biblioteca: pip install hidapi")

    urls = [args.url] if args.url else candidate_urls()
    source = None
    device = None
    last_message = None
    try:
        while True:
            try:
                if not args.mostrar and vial_open():
                    if device is not None:
                        device.close()  # libera o teclado para o Vial
                        device = None
                    message = "Pausado enquanto o Vial estiver aberto"
                else:
                    if args.simular:
                        values = [45, 62, 30, 55]
                    else:
                        found, values = find_stats([source] if source else urls)
                        if found != source:
                            source = found
                            print(f"Lendo de {source}", flush=True)
                    if not args.mostrar:
                        if device is None:
                            device = open_keyboard(hid)
                        send(device, values)
                    message = describe(values)
            except (OSError, ValueError) as error:
                source = None  # na proxima volta procura de novo em todos
                message = f"Erro: {error}"
                if device is not None:
                    device.close()
                    device = None
            if message != last_message:
                print(message, flush=True)
                last_message = message
            time.sleep(INTERVAL)
    except KeyboardInterrupt:
        pass
    finally:
        if device is not None:
            device.close()


if __name__ == "__main__":
    main()
