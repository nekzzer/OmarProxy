#!/usr/bin/env python3
"""Local protocol-774 account integration test; no third-party modules or remote bots.

Build first: cargo build --offline
Run: python3 tools/auth-test.py
Uses an isolated account database and an ephemeral localhost port.
"""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get("OMAR_TEST_BINARY", ROOT / "target/debug/omarproxy"))
SIDEBAR_ROWS = 10


def vint(value):
    result = bytearray()
    while value > 127:
        result.append((value & 127) | 128)
        value >>= 7
    return bytes(result + bytes([value]))


def string(value):
    data = value.encode()
    return vint(len(data)) + data


def nbt_string(value):
    data = value.encode()
    return b"\x08" + struct.pack(">H", len(data)) + data


def information(locale):
    return string(locale) + bytes([8]) + vint(0) + bytes([1, 127]) + vint(1) + bytes([0, 1]) + vint(0)


CLIENT_BRAND = string("minecraft:brand") + string("fabric")


def take_varint(data):
    value = 0
    for i, byte in enumerate(data[:5]):
        value |= (byte & 127) << (i * 7)
        if byte < 128:
            return value, data[i + 1:]
    raise AssertionError("Malformed VarInt")


class Client:
    def __init__(self, port, name, source="127.0.0.2"):
        self.socket = socket.create_connection(("127.0.0.1", port), timeout=10,
                                               source_address=(source, 0))
        self.state = "login"
        self.scoreboard = []
        self.tab = None
        self.information = information("ru_ru")
        self.send(0, vint(774) + string("127.0.0.1") + struct.pack(">H", port) + vint(2))
        self.send(0, string(name) + uuid.uuid4().bytes)
        assert self.read()[0] == 2
        self.send(3)
        self.state = "configuration"
        self.send(0, self.information)
        self.send(2, CLIENT_BRAND)
        self.send(2, string("example:one_time_message") + b"do not replay")
        while self.read()[0] != 3:
            pass
        self.send(3)
        self.state = "play"
        while len(self.scoreboard) < SIDEBAR_ROWS:
            self.read()
        assert self.tab is not None
        self.auto_login = any("Лимит ботов".encode() in body for body in self.scoreboard)
        assert ("Боты: ".encode() in self.tab) == self.auto_login
        assert (nbt_string("/omar")[1:] in self.tab) == self.auto_login
        if self.auto_login:
            self.until("Вход по сохранённой сессии")
        else:
            while True:
                pid, body = self.read()
                if pid == 0x77:
                    assert b"/login" in body or b"/register" in body
                    break

    def close(self):
        self.socket.close()

    def send(self, pid, body=b""):
        frame = vint(pid) + body
        self.socket.sendall(vint(len(frame)) + frame)

    def exact(self, n):
        data = bytearray()
        while len(data) < n:
            part = self.socket.recv(n - len(data))
            assert part, "Unexpected disconnect"
            data.extend(part)
        return bytes(data)

    def read(self):
        prefix = bytearray()
        while True:
            byte = self.exact(1)[0]
            prefix.append(byte)
            if byte < 128:
                break
        size, _ = take_varint(prefix)
        pid, body = take_varint(self.exact(size))
        if self.state == "play":
            if pid == 0x6C:
                self.scoreboard.append(body)
            elif pid == 0x78:
                self.tab = body
            elif pid == 0x2B:
                self.send(0x1B, body)
            elif pid == 0x46:
                teleport, _ = take_varint(body)
                self.send(0, vint(teleport))
            elif pid == 0x74:
                self.send(0x0F)
                self.state = "configuration"
                
                self.send(0, self.information)
                self.send(2, CLIENT_BRAND)
        elif self.state == "configuration" and pid == 4:
            self.send(4, body)
        elif self.state == "configuration" and pid == 3:
            
            pass
        return pid, body

    def until(self, text):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            pid, body = self.read()
            if pid == 0x77 and text.encode() in body:
                return body.decode(errors="replace")
        raise AssertionError(f"Missing response: {text}")

    def command(self, command, expected):
        self.send(6, string(command))
        return self.until(expected)

    def chat(self, message, expected):
        self.send(8, string(message))
        return self.until(expected)

    def check_menu(self, nickname):
        self.send(6, string("omar"))
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            pid, body = self.read()
            if pid == 0x8A:
                assert b"minecraft:multi_action" in body
                assert b"\x08\x00\x07initial" + nbt_string(nickname)[1:] in body
                for action in ("connect $(address) $(nickname)", "version", "bots list",
                               "settings", "plan", "plans", "help"):
                    assert nbt_string(action)[1:] in body
                return
        raise AssertionError("OmarProxy menu missing")


def backend_checks(alice):
    """A local fixture exercises reconfiguration and identity preservation in relay."""
    errors = []
    listener = socket.socket()
    listener.bind(("127.0.0.1", 0))
    listener.listen()
    listener.settimeout(10)
    port = listener.getsockname()[1]

    def run():
        try:
            
            connection, _ = listener.accept()
            with connection:
                peer = Client.__new__(Client)
                peer.socket, peer.state = connection, "fixture"
                peer.read()
                peer.read()
                peer.send(0, string(json.dumps({"version": {"name": "fixture", "protocol": 774}})))
            connection, _ = listener.accept()
            connection.settimeout(10)
            with connection:
                peer.socket = connection
                peer.read()
                pid, login = peer.read()
                assert pid == 0 and b"eralp1337" in login
                peer.send(5, string("example:cookie"))
                assert peer.read() == (4, string("example:cookie") + b"\x00")
                peer.send(2, uuid.uuid4().bytes + string("eralp1337") + vint(0))
                assert peer.read()[0] == 3
                assert peer.read() == (0, information("en_us"))
                assert peer.read() == (2, CLIENT_BRAND)
                peer.send(3)  
                assert peer.read()[0] == 3
                peer.send(0x78, nbt_string("FixtureHeader") + nbt_string("FixtureFooter"))
                message = b"BACKEND_READY"
                peer.send(0x77, b"\x08" + struct.pack(">H", len(message)) + message + b"\x00")
                pid, command = peer.read()
                assert pid == 6 and b"login backend-test-pass" in command
                message = b"BACKEND_LOGIN_FORWARDED"
                peer.send(0x77, b"\x08" + struct.pack(">H", len(message)) + message + b"\x00")
                peer.send(0x74)
                assert peer.read()[0] == 0x0F
                assert peer.read() == (0, information("en_us"))
                assert peer.read() == (2, CLIENT_BRAND)
                peer.send(4, struct.pack(">q", 12345))
                assert peer.read() == (4, struct.pack(">q", 12345))
                peer.send(3)
                assert peer.read()[0] == 3
                peer.send(0x77, nbt_string("SECOND_CONFIGURATION_READY") + b"\x00")
                
                peer.send(0x20, nbt_string("Fixture\n\nTEST_KICK"))
        except Exception as error:
            errors.append(error)
        finally:
            listener.close()

    thread = threading.Thread(target=run, daemon=True)
    thread.start()
    alice.information = information("en_us")
    alice.send(0x0D, alice.information)
    alice.send(6, string(f"connect localhost:{port} eralp1337"))
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        pid, _ = alice.read()
        if alice.state == "configuration" and pid == 3:
            alice.send(3)
            alice.state = "play"
            break
    else:
        raise AssertionError("Backend reconfiguration failed")
    alice.until("BACKEND_READY")
    assert "Боты: ".encode() in alice.tab and alice.tab.endswith(b"FixtureFooter")
    assert b" / 1500   " in alice.tab
    alice.check_menu("AuthAlice")
    backend_help = alice.command("help", "Команды OmarProxy")
    assert "/spawn" not in backend_help and "/help 2" in backend_help
    assert "/bots follow" in alice.command("help 5", "Движение")
    assert "/bots figure" in alice.command("help 6", "Построения")
    assert "/bots chat" in alice.command("help 7", "Действия")
    alice.command("prefix $", "$help")
    custom_backend_help = alice.chat("$help 5", "Движение")
    assert "$bots follow" in custom_backend_help and "/spawn" not in custom_backend_help
    assert "1500" in alice.chat("$plan", "STARTER")
    alice.command("prefix /", "/help")
    alice.send(6,string("bots figure"))
    deadline=time.monotonic()+12
    while time.monotonic()<deadline:
        pid,body=alice.read()
        if pid==0x8A:
            assert b"bots figure circle $(spacing)" in body and b"bots figure off" in body
            break
    else:
        raise AssertionError("Formation menu missing")
    alice.command("bots chat Привет  всем", "нет твоих ботов онлайн")
    alice.chat(".bots chat /help", "нет твоих ботов онлайн")
    assert "1500" in alice.command("plan", "STARTER")
    alice.command("plan give AuthAlice ULTRA", "только администратору")
    alice.command("bots connect 1501 0 localhost", "Лимит тарифа: 1500")
    alice.chat(".bots connect 1501 0 localhost", "Лимит тарифа: 1500")
    alice.command("login backend-test-pass", "BACKEND_LOGIN_FORWARDED")
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        pid, _ = alice.read()
        if alice.state == "configuration" and pid == 3:
            alice.send(3)
            alice.state = "play"
            break
    else:
        raise AssertionError("Repeated backend reconfiguration failed")
    alice.until("SECOND_CONFIGURATION_READY")
    while True:
        pid, _ = alice.read()
        if alice.state == "configuration" and pid == 3:
            alice.send(3)
            alice.state = "play"
            break
    notice = alice.until("TEST_KICK")
    assert all(part in notice for part in (
        "Кик с сервера", "Сервер: ", f"localhost:{port}", f"127.0.0.1:{port}",
        "Причина: ", "Fixture\nTEST_KICK", "Ты в лобби."
    ))
    assert "1500" in alice.command("plan", "STARTER")
    alice.close()
    thread.join(timeout=5)
    assert not thread.is_alive(), "Backend fixture did not stop"
    assert not errors, errors


def main():
    clients = []
    process = None
    with tempfile.TemporaryDirectory(prefix="omar-auth-e2e-") as tmp:
        database = Path(tmp) / "accounts.json"
        env = dict(os.environ, OMAR_ACCOUNTS=str(database), OMAR_PROXY_AUTO_REFRESH="0")
        subprocess.run([str(BINARY), "--init-admin"], input=b"integration-admin-pass",
                       env=env, cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        env["OMAR_LISTEN"] = f"127.0.0.1:{port}"

        def start():
            log = open(Path(tmp) / "server.log", "ab")
            proc = subprocess.Popen([str(BINARY)], env=env, cwd=ROOT,
                                    stdin=subprocess.DEVNULL, stdout=log, stderr=log)
            log.close()
            for _ in range(100):
                assert proc.poll() is None, "Test server failed to start"
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.1):
                        return proc
                except OSError:
                    time.sleep(.05)
            proc.terminate()
            proc.wait(timeout=5)
            raise AssertionError("Test server startup timeout")

        def connect(name, source="127.0.0.2"):
            client = Client(port, name, source)
            clients.append(client)
            return client

        try:
            process = start()
            alice = connect("AuthAlice")
            assert any(b"/login" in body for body in alice.scoreboard)
            assert any(b"/reg" in body for body in alice.scoreboard)
            assert all(nbt_string("/omar")[1:] not in body for body in alice.scoreboard)
            login_help = alice.command("help", "Команды OmarProxy")
            assert "/l" in login_help and "/reg" in login_help and "suggest_command" in login_help
            for command in ["connect 127.0.0.1:1", "bots connect 1 0 localhost",
                            "settings proxy off", "plan give AuthAlice ULTRA", "omar"]:
                alice.command(command, "/register")
            alice.chat(".bots connect 1 0 localhost", "/register")
            alice.command("reg integration-user-pass mismatch", "не совпадают")
            success = alice.command("reg integration-user-pass integration-user-pass", "Вход выполнен")
            assert "Сохранён на 8 ч." in success
            assert b" / 300   " in alice.tab and b"/omar" in alice.tab
            assert "/omar" not in success, "Login success should not contain extra hints"
            sidebar = alice.scoreboard[-SIDEBAR_ROWS:]
            assert any("Лимит ботов".encode() in body for body in sidebar), "Sidebar must update before login success"
            assert not any(b"/login" in body or b"/reg" in body for body in sidebar)
            alice.check_menu("AuthAlice")
            help_message = alice.command("help", "Команды OmarProxy")
            assert "suggest_command" in help_message and "color" in help_message
            assert "/omar" in help_message and "/spawn" in help_message
            assert "run_command" in help_message and "/help 2" in help_message
            assert "Страница 2 ▶" in help_message and "◀ Страница" not in help_message
            second_page = alice.command("help 2", "Аккаунт")
            assert "/help 1" in second_page and "/help 3" in second_page
            assert "/plan give" not in second_page
            assert "/bots connect" in alice.command("help 3", "Мои боты")
            assert "/settings pattern" in alice.command("help 4", "Настройки ботов")
            last_page = alice.command("help 8", "Инвентарь на сервере")
            assert "/bots invmirror" in last_page and "/help 7" in last_page and "/help 9" not in last_page
            for invalid in ("0", "9", "два", "2 3"):
                alice.command(f"help {invalid}", "Введи номер страницы от 1 до 8")
            unknown = alice.command("no_such_command", "Неизвестная команда")
            assert "/help" in unknown and "/omar" not in unknown
            alice.command("prefix $", "$help")
            custom_help = alice.chat("$help", "Команды OmarProxy")
            assert "$omar" in custom_help and "/help 2" in custom_help
            assert "$bots connect" in alice.chat("$help 3", "Мои боты")
            assert "FREE" in alice.chat("$plan", "FREE")
            assert "$help" in alice.chat("$no_such_command", "Неизвестная команда")
            alice.command("prefix /", "/help")
            assert "FREE" in alice.command("plan", "FREE")
            alice.command("plan give AuthAlice ULTRA", "только администратору")
            alice.command("bots connect 301 0 localhost", "Лимит тарифа: 300")
            alice.chat(".bots connect 301 0 localhost", "Лимит тарифа: 300")
            second = connect("AuthSecond")
            second.command("register another-user-pass another-user-pass", "IP")
            duplicate = connect("AUTHALICE", "127.0.0.3")
            duplicate.command("login integration-user-pass", "уже в сети")
            admin = connect("ERALP1337", "127.0.0.4")
            admin.command("l incorrect-admin-pass", "Неверный пароль")
            admin.command("l integration-admin-pass", "Вход выполнен")
            assert b" / 10000   " in admin.tab
            assert "/plan give" in admin.command("help 9", "Администратор")
            admin.command("plan give AuthAlice STARTER 7", "Тариф выдан")
            assert "1500" in alice.command("plan", "STARTER")
            alice.command("bots connect 1501 0 localhost", "Лимит тарифа: 1500")
            backend_checks(alice)
            time.sleep(.1)
            alice = connect("authalice")
            assert alice.auto_login, "Same IP should resume the proxy account"
            admin.command("plan give AuthAlice FREE", "Тариф выдан")
            assert "300" in alice.command("plan", "FREE")
            admin.command("plan give AuthAlice PRO", "Тариф выдан")
            assert "349" in admin.command("plans", "ULTRA")
            for client in clients:
                client.close()
            clients.clear()
            process.terminate()
            process.wait(timeout=5)
            saved = json.loads(database.read_text())
            assert len(saved["accounts"]) == 2
            assert saved["accounts"]["authalice"]["plan"] == "PRO"
            assert "integration-user-pass" not in database.read_text()
            process = start()
            alice = connect("authalice")
            assert alice.auto_login, "Remembered login must survive a server restart"
            assert "3000" in alice.command("plan", "PRO")
            alice.close()
            time.sleep(.1)
            alice = connect("authalice", "127.0.0.5")
            assert not alice.auto_login, "A new IP must require the password"
            alice.command("login integration-user-pass", "Вход выполнен")
            second = connect("AuthSecond")
            second.command("register another-user-pass another-user-pass", "IP")
            print("PASS: limbo guards, registration/login, IP uniqueness, duplicate sessions, "
                  "admin permissions, bot quotas, backend identity/commands, cached client settings/brand, duplicate suppression, repeated reconfiguration, login cookies, plans and remembered login")
        finally:
            for client in clients:
                client.close()
            if process is not None and process.poll() is None:
                process.terminate()
                process.wait(timeout=5)


if __name__ == "__main__":
    main()
