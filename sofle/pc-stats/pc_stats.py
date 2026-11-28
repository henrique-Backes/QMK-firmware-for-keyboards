"""Envia uso e temperatura de CPU/GPU para o Sofle RGB (PandaKB) via Raw HID.

Requisitos:
  - LibreHardwareMonitor aberto, com Options > Remote Web Server > Run
  - pip install hidapi

Uso:
  python pc_stats.py             envia ao teclado
  python pc_stats.py --mostrar   so mostra os valores lidos (sem teclado)
  python pc_stats.py --simular   envia valores fixos (sem LibreHardwareMonitor)
"""

import argparse
import json
import re
import sys
import time
import urllib.request

URL = "http://localhost:8085/data.json"
VID, PID = 0xFC32, 0x0287            # info.json do firmware da PandaKB
USAGE_PAGE, USAGE = 0xFF60, 0x61     # interface Raw HID do QMK/Vial
CMD = 0xA0
NA = 0xFF
PACKET = 32
INTERVAL = 1.0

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


def describe(values):
    cpu_load, cpu_temp, gpu_load, gpu_temp = ("--" if v == NA else v for v in values)
    return f"CPU {cpu_load}% {cpu_temp}C | GPU {gpu_load}% {gpu_temp}C"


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
    parser.add_argument("--url", default=URL, help="endereco do data.json")
    args = parser.parse_args()

    hid = None
    if not args.mostrar:
        try:
            import hid
        except ImportError:
            sys.exit("Falta a biblioteca: pip install hidapi")

    device = None
    last_message = None
    try:
        while True:
            try:
                values = [45, 62, 30, 55] if args.simular else read_stats(args.url)
                if not args.mostrar:
                    if device is None:
                        device = open_keyboard(hid)
                    send(device, values)
                message = describe(values)
            except (OSError, ValueError) as error:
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
