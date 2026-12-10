#!/usr/bin/env python3
"""Drives a running Debug build through its test socket.

Only meaningful against a Debug build: the endpoint is compiled out of Release.
Start the app first, then run this.
"""
import os
import socket
import sys
import time

COMMANDS = [
    ("state", "读取状态"),
    ("scan", "扫描按钮"),
    ("storage", "存储分析按钮"),
    ("apps", "应用列表按钮"),
    ("audit", "审计日志按钮"),
    ("doctor", "诊断按钮"),
    ("settings", "设置按钮"),
    ("selectAll", "全选按钮"),
    ("clearSelection", "清空选择按钮"),
    ("toggleFirst", "单项勾选按钮"),
    ("toggleFirst", "再次点击取消"),
    ("state", "最终状态"),
]


def find_socket() -> str:
    uid = os.getuid()
    roots = [os.environ.get("TMPDIR", "/tmp"), "/tmp"]
    for root in roots:
        candidate = os.path.join(root, f"cleanx-test-{uid}.sock")
        if os.path.exists(candidate):
            return candidate
    for base, _, files in os.walk("/var/folders"):
        for name in files:
            if name == f"cleanx-test-{uid}.sock":
                return os.path.join(base, name)
        # the search is shallow on purpose; /var/folders is deep
        if base.count("/") > 7:
            continue
    return ""


def send(path: str, command: str) -> str:
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.settimeout(90)
    try:
        sock.connect(path)
        sock.sendall(command.encode())
        return sock.recv(4096).decode().strip()
    finally:
        sock.close()


def main() -> int:
    path = find_socket()
    if not path:
        print("未找到测试端点。请先启动 Debug 构建，且应用需运行中。")
        return 2

    failures = 0
    for command, label in COMMANDS:
        try:
            response = send(path, command)
        except Exception as error:  # noqa: BLE001 - reported, not raised
            print(f"  FAIL {label:<14} {command:<14} {error}")
            failures += 1
            continue
        if response.startswith("error:"):
            print(f"  FAIL {label:<14} {command:<14} {response}")
            failures += 1
            continue
        if "error=set" in response:
            print(f"  FAIL {label:<14} {command:<14} 应用报错: {response}")
            failures += 1
            continue
        print(f"  PASS {label:<14} {command:<14} {response}")
        time.sleep(0.2)

    print("ALL PASS" if failures == 0 else f"{failures} FAILURES")
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
