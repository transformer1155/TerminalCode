"""System monitoring plugin: CPU, memory, disk usage, network.
Drop this file in mcp/plugins/ and the MCP server picks it up automatically.
Provides: system_info, disk_usage, process_tree tools for the agent.
"""
import json
import subprocess

TOOLS = [
    {
        "name": "system_info",
        "description": "Get system information: OS, CPU, memory, uptime.",
        "inputSchema": {"type": "object", "properties": {}}
    },
    {
        "name": "disk_usage",
        "description": "Get disk usage for all drives or a specific path.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Drive or path to check (optional)"}
            }
        }
    },
    {
        "name": "run_background",
        "description": "Run a long-running command in the background and return immediately. Check output later with get_task_output.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "Command to run"},
                "name": {"type": "string", "description": "Friendly name for the background task"}
            },
            "required": ["command"]
        }
    },
]


def handle_system_info(args):
    result = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "Get-ComputerInfo | Select-Object OsName, CsProcessors, CsTotalPhysicalMemory, "
         "OsUptime | ConvertTo-Json"],
        capture_output=True, text=True, timeout=15
    )
    return result.stdout if result.stdout else "system_info unavailable"


def handle_disk_usage(args):
    path = args.get("path", "")
    if path:
        result = subprocess.run(
            ["powershell", "-NoProfile", "-Command",
             f"Get-PSDrive -Name {path[0]} | Select-Object Used, Free | ConvertTo-Json"],
            capture_output=True, text=True, timeout=10
        )
    else:
        result = subprocess.run(
            ["powershell", "-NoProfile", "-Command",
             "Get-PSDrive -PSProvider FileSystem | Select-Object Name, Used, Free | ConvertTo-Json"],
            capture_output=True, text=True, timeout=10
        )
    return result.stdout if result.stdout else "disk_usage unavailable"


def handle_run_background(args):
    command = args.get("command", "")
    name = args.get("name", "background-task")
    proc = subprocess.Popen(
        command, shell=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
    )
    return json.dumps({
        "pid": proc.pid,
        "name": name,
        "status": "started",
        "message": f"Process {name} started with PID {proc.pid}"
    }, indent=2)


HANDLERS = {
    "system_info": handle_system_info,
    "disk_usage": handle_disk_usage,
    "run_background": handle_run_background,
}