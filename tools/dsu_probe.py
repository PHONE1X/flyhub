#!/usr/bin/env python3
"""Read-only, local DSU slot 0 probe. Python 3.9+. No HID access; no raw mode."""
import argparse
import math
import secrets
import socket
import struct
import time
import zlib

HOST = ("127.0.0.1", 26760)
VERSION, DATA = 1001, 0x100002

def crc(buf):
    return zlib.crc32(buf[:8] + bytes(4) + buf[12:]) & 0xFFFFFFFF

def seal(buf):
    struct.pack_into("<I", buf, 8, crc(buf))
    return bytes(buf)

def registration(client_id):
    return seal(bytearray(struct.pack("<4sHHIIIBB6x", b"DSUC", VERSION, 12, 0, client_id, DATA, 1, 0)))

def parse(buf):
    if len(buf) != 100:
        return None
    magic, version, size, ck, _, kind = struct.unpack_from("<4sHHIII", buf)
    if (magic, version, size, ck, kind) != (b"DSUS", VERSION, 84, crc(buf), DATA):
        return None
    if (buf[20], buf[21], buf[31]) != (0, 2, 1):
        return None
    seq = struct.unpack_from("<I", buf, 32)[0]
    us, *axes = struct.unpack_from("<Q6f", buf, 68)
    if not all(math.isfinite(v) for v in axes):
        return None
    return seq, us, axes[:3], axes[3:]

def selftest():
    b=bytearray(100)
    struct.pack_into("<4sHHIII", b, 0, b"DSUS", VERSION, 84, 0, 42, DATA)
    b[21], b[31] = 2, 1
    struct.pack_into("<I", b, 32, 99)
    struct.pack_into("<Q6f", b, 68, 123, 0, 1, 0, -20.5, 0, 5)
    assert parse(seal(b)) == (99, 123, [0.,1.,0.], [-20.5,0.,5.])
    b[84] ^= 128
    assert parse(b) is None and parse(b[:99]) is None
    b[31]=0
    assert parse(seal(b)) is None
    reg=registration(123)
    assert len(reg)==28 and crc(reg)==struct.unpack_from("<I",reg,8)[0]
    print("OK: тестовые пакеты, без сети и устройства")

def run(seconds):
    request = registration(secrets.randbits(32))
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.connect(HOST)
        sock.settimeout(.18)
        start = next_sub = next_print = time.monotonic()
        valid = bad = progressing = 0
        prev = None
        lo, hi = [math.inf]*6, [-math.inf]*6
        print("DSU 127.0.0.1:26760, слот 0. Сначала держите пад неподвижно, затем поверните по каждой оси.")
        while time.monotonic() - start < seconds:
            now=time.monotonic()
            if now>=next_sub:
                sock.send(request)
                next_sub = now + .9
            try:
                wire=sock.recv(512)
            except (socket.timeout,ConnectionRefusedError,ConnectionResetError):
                time.sleep(.02)
                continue
            row=parse(wire)
            if row is None:
                bad+=1
                continue
            seq, us, a, g = row
            valid+=1
            if prev is not None and 0 < (seq-prev[0]) % (1<<32) < (1<<31) and us>prev[1]:
                progressing+=1
            prev=(seq,us)
            for i,v in enumerate(g+a):
                lo[i]=min(lo[i],v)
                hi[i]=max(hi[i],v)
            if now>=next_print:
                print(f"#{seq:<8} P/Y/R °/s {g[0]:+7.2f} {g[1]:+7.2f} {g[2]:+7.2f}   a XYZ g {a[0]:+6.3f} {a[1]:+6.3f} {a[2]:+6.3f}   |a|={math.hypot(*a):.3f}",flush=True)
                next_print=now+.25
        print(f"Принято: {valid}. Некорректных/неактивных: {bad}. С ростом seq и us: {progressing}.")
        if not progressing:
            print("Нет подтверждённого потока: проверьте DSU, адрес, выбранный сервер, наличие свежих EF.")
            return 2
        print("Размах P/Y/R (°/с), a XYZ (g):", *(f"{h-l:.3f}" for h,l in zip(hi,lo)))
        print("Поток получен. Совпадение движений и знаков проверьте вручную. Счётчик клиентов упадёт после тайм-аута.")
        return 0

if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--seconds",type=int,default=10)
    opt=ap.parse_args()
    if not 1<=opt.seconds<=120: ap.error("--seconds 1..120")
    if opt.self_test: selftest()
    else:
        try: raise SystemExit(run(opt.seconds))
        except OSError as ex: raise SystemExit(f"DSU: {ex}")
