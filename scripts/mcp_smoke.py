#!/usr/bin/env python3
import json
import os
import select
import socket
import subprocess
import sys

TOKEN = "0123456789abcdef0123456789abcdef"
INITIALIZE = {
    "jsonrpc": "2.0",
    "id": 1,
    "method": "initialize",
    "params": {
        "protocolVersion": "2025-11-25",
        "capabilities": {},
        "clientInfo": {"name": "mcp-smoke", "version": "1.0.0"},
    },
}


def send(process, message):
    process.stdin.write((json.dumps(message, separators=(",", ":")) + "\n").encode())
    process.stdin.flush()


def receive(reader):
    ready, _, _ = select.select([reader], [], [], 5)
    if not ready:
        raise RuntimeError("timed out waiting for MCP response")
    line = reader.readline()
    if not line:
        raise RuntimeError("MCP relay closed before answering")
    return json.loads(line)


def reply(connection, message):
    connection.sendall((json.dumps(message, separators=(",", ":")) + "\n").encode())


def main():
    helper = sys.argv[1] if len(sys.argv) > 1 else "target/debug/nookmoor-mcp"
    listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", 0))
    listener.listen(1)
    listener.settimeout(5)
    port = listener.getsockname()[1]
    env = os.environ.copy()
    env.update({"NOOKMOOR_MCP_PORT": str(port), "NOOKMOOR_MCP_TOKEN": TOKEN})
    process = subprocess.Popen(
        [helper, "--nookmoor-mcp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
    )
    try:
        connection, _ = listener.accept()
        reader = connection.makefile("rb")
        auth = reader.readline().decode().strip()
        assert auth == TOKEN, "MCP authentication did not match"
        send(process, INITIALIZE)
        send(process, {"jsonrpc": "2.0", "method": "notifications/initialized"})
        send(process, {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
        process.stdin.close()
        initialize_request = receive(reader)
        assert initialize_request["method"] == "initialize"
        reply(connection, {
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "protocolVersion": "2025-11-25",
                "capabilities": {"tools": {"listChanged": False}},
                "serverInfo": {"name": "nookmoor", "version": "smoke"},
            },
        })
        initialized = receive(process.stdout)
        assert initialized["id"] == 1
        assert initialized["result"]["protocolVersion"] == "2025-11-25"

        notification = receive(reader)
        assert notification["method"] == "notifications/initialized"
        tools_request = receive(reader)
        assert tools_request["method"] == "tools/list"
        definitions = [
            "list_models",
            "get_usage",
            "list_bots",
            "list_tasks",
            "get_task",
            "create_task",
            "ask_bot",
            "update_task_tags",
        ]
        reply(connection, {
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "tools": [{"name": name, "description": name, "inputSchema": {"type": "object"}} for name in definitions]
            },
        })
        tools = receive(process.stdout)["result"]["tools"]
        names = {tool["name"] for tool in tools}
        assert names == {
            "list_models",
            "get_usage",
            "list_bots",
            "list_tasks",
            "get_task",
            "create_task",
            "ask_bot",
            "update_task_tags",
        }
        connection.close()
        print("MCP relay authentication, initialize and eight-tool discovery passed")
    finally:
        listener.close()
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)
        stderr = process.stderr.read().decode().strip()
        if stderr:
            print(stderr, file=sys.stderr)


if __name__ == "__main__":
    main()
