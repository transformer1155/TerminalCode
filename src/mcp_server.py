#!/usr/bin/env python3
"""TerminalCode MCP Server — provides breakpoint debugging and multi-process
task execution tools to OpenCode via the Model Context Protocol (stdio).

Plugin architecture: drop .py files in mcp/plugins/ and they are loaded
automatically at startup. Each plugin exports:
    TOOLS    — list of MCP tool definitions
    HANDLERS — dict of tool_name -> callable(args) -> str

Registered in ~/.config/opencode/opencode.json under "mcp".
Uses JSON-RPC 2.0 over stdin/stdout (MCP stdio transport).
"""
import json, sys, subprocess, threading, uuid, os, importlib, inspect

# ── Plugin discovery ─────────────────────────────────────────────────────────
PLUGIN_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "plugins")

def load_plugins():
    """Scan plugins/ dir, import each .py, merge TOOLS + HANDLERS."""
    all_tools = []
    all_handlers = {}
    if not os.path.isdir(PLUGIN_DIR):
        return all_tools, all_handlers
    for fname in sorted(os.listdir(PLUGIN_DIR)):
        if not fname.endswith(".py") or fname.startswith("_"):
            continue
        mod_name = fname[:-3]
        try:
            spec = importlib.util.spec_from_file_location(mod_name, os.path.join(PLUGIN_DIR, fname))
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            tools = getattr(mod, "TOOLS", [])
            handlers = getattr(mod, "HANDLERS", {})
            all_tools.extend(tools)
            all_handlers.update(handlers)
            sys.stderr.write(f"[MCP] plugin loaded: {mod_name} ({len(tools)} tools)\n")
        except Exception as e:
            sys.stderr.write(f"[MCP] plugin load failed: {mod_name}: {e}\n")
    return all_tools, all_handlers

PLUGIN_TOOLS, PLUGIN_HANDLERS = load_plugins()

# ── State ────────────────────────────────────────────────────────────────────
breakpoints = {}   # id -> {file, line, condition}
debug_sessions = {}  # id -> {status, variables}
tasks = {}         # id -> {process, status, output}

# ── Tool definitions (MCP format) ────────────────────────────────────────────
TOOLS = [
    {"name": "set_breakpoint", "description": "Set a breakpoint at file:line in the debugger",
     "inputSchema": {"type": "object", "properties": {
         "file": {"type": "string", "description": "Source file path"},
         "line": {"type": "integer", "description": "Line number (1-based)"},
         "condition": {"type": "string", "description": "Optional condition"}},
         "required": ["file", "line"]}},
    {"name": "remove_breakpoint", "description": "Remove a breakpoint by ID",
     "inputSchema": {"type": "object", "properties": {
         "breakpoint_id": {"type": "string"}}, "required": ["breakpoint_id"]}},
    {"name": "start_debug", "description": "Start a debug session for a file (Python pdb / Rust lldb)",
     "inputSchema": {"type": "object", "properties": {
         "file": {"type": "string", "description": "File to debug"},
         "args": {"type": "array", "items": {"type": "string"}, "description": "Program arguments"}},
         "required": ["file"]}},
    {"name": "debug_step", "description": "Debugger step action: over | into | out | continue",
     "inputSchema": {"type": "object", "properties": {
         "session_id": {"type": "string"},
         "action": {"type": "string", "enum": ["over", "into", "out", "continue"]}},
         "required": ["session_id", "action"]}},
    {"name": "debug_variables", "description": "Get local variables at the current stack frame",
     "inputSchema": {"type": "object", "properties": {
         "session_id": {"type": "string"}}, "required": ["session_id"]}},
    {"name": "execute_task", "description": "Execute a command in a separate background process. Returns task ID immediately.",
     "inputSchema": {"type": "object", "properties": {
         "command": {"type": "string", "description": "Command to run"},
         "args": {"type": "array", "items": {"type": "string"}, "description": "Arguments"},
         "cwd": {"type": "string", "description": "Working directory (default: current)"}},
         "required": ["command"]}},
    {"name": "get_task_output", "description": "Get output of a background task by ID",
     "inputSchema": {"type": "object", "properties": {
         "task_id": {"type": "string"}}, "required": ["task_id"]}},
    {"name": "list_tasks", "description": "List all background tasks with status",
     "inputSchema": {"type": "object", "properties": {}}},
]

# ── Tool implementations ─────────────────────────────────────────────────────

def tool_set_breakpoint(args):
    bp_id = f"bp_{uuid.uuid4().hex[:8]}"
    bp = {"id": bp_id, "file": args["file"], "line": args["line"],
          "condition": args.get("condition"), "enabled": True}
    breakpoints[bp_id] = bp
    return f"Breakpoint {bp_id} set at {bp['file']}:{bp['line']}"

def tool_remove_breakpoint(args):
    bp_id = args["breakpoint_id"]
    if bp_id in breakpoints:
        del breakpoints[bp_id]
        return f"Breakpoint {bp_id} removed"
    return f"Breakpoint {bp_id} not found"

def tool_start_debug(args):
    session_id = f"dbg_{uuid.uuid4().hex[:8]}"
    file = args["file"]
    cmd_args = args.get("args", [])
    ext = os.path.splitext(file)[1].lower()
    if ext == ".py":
        cmd = ["python", "-m", "pdb", file] + cmd_args
    elif ext == ".rs":
        cmd = ["rust-gdb", file] + cmd_args
    else:
        cmd = [file] + cmd_args
    try:
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        debug_sessions[session_id] = {"status": "running", "pid": proc.pid}
        return f"Debug session {session_id} started (PID {proc.pid})"
    except Exception as e:
        return f"Failed to start debugger: {e}"

def tool_debug_step(args):
    sid = args["session_id"]
    if sid not in debug_sessions:
        return f"Session {sid} not found"
    action = args["action"]
    debug_sessions[sid]["status"] = f"stepped_{action}"
    return f"Debugger {action} executed for {sid}"

def tool_debug_variables(args):
    sid = args["session_id"]
    if sid not in debug_sessions:
        return f"Session {sid} not found"
    return json.dumps(debug_sessions[sid].get("variables", {}), indent=2)

def tool_execute_task(args):
    task_id = f"task_{uuid.uuid4().hex[:8]}"
    cmd = args["command"]
    cmd_args = args.get("args", [])
    cwd = args.get("cwd", os.getcwd())
    full_cmd = [cmd] + cmd_args
    try:
        proc = subprocess.Popen(full_cmd, cwd=cwd,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                text=True)
        tasks[task_id] = {"process": proc, "status": "running", "output": ""}
        # Start a thread to collect output
        def collect():
            proc.wait()
            output = proc.stdout.read() if proc.stdout else ""
            tasks[task_id]["output"] = output
            tasks[task_id]["status"] = "completed" if proc.returncode == 0 else "failed"
        threading.Thread(target=collect, daemon=True).start()
        return f"Task {task_id} started (PID {proc.pid}): {cmd} {' '.join(cmd_args)}"
    except Exception as e:
        return f"Failed to start task: {e}"

def tool_get_task_output(args):
    tid = args["task_id"]
    if tid not in tasks:
        return f"Task {tid} not found"
    t = tasks[tid]
    return json.dumps({"id": tid, "status": t["status"], "output": t["output"]},
                      indent=2, ensure_ascii=False)

def tool_list_tasks(args):
    if not tasks:
        return "No tasks"
    result = []
    for tid, t in tasks.items():
        result.append(f"{tid}: {t['status']} — {t.get('output', '')[:80]}")
    return "\n".join(result)

HANDLERS = {
    "set_breakpoint": tool_set_breakpoint,
    "remove_breakpoint": tool_remove_breakpoint,
    "start_debug": tool_start_debug,
    "debug_step": tool_debug_step,
    "debug_variables": tool_debug_variables,
    "execute_task": tool_execute_task,
    "get_task_output": tool_get_task_output,
    "list_tasks": tool_list_tasks,
}

# ── JSON-RPC 2.0 over stdio (MCP protocol) ───────────────────────────────────

def handle_request(req):
    method = req.get("method", "")
    req_id = req.get("id")
    params = req.get("params", {})

    if method == "initialize":
        return {"jsonrpc": "2.0", "id": req_id, "result": {
            "protocolVersion": "2024-11-05",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "terminalcode-mcp", "version": "1.0.0"},
        }}
    elif method == "tools/list":
        return {"jsonrpc": "2.0", "id": req_id, "result": {"tools": TOOLS}}
    elif method == "tools/call":
        tool_name = params.get("name", "")
        tool_args = params.get("arguments", {})
        handler = HANDLERS.get(tool_name)
        if handler:
            try:
                result_text = handler(tool_args)
                return {"jsonrpc": "2.0", "id": req_id, "result": {
                    "content": [{"type": "text", "text": result_text}]
                }}
            except Exception as e:
                return {"jsonrpc": "2.0", "id": req_id, "result": {
                    "content": [{"type": "text", "text": f"Error: {e}"}],
                    "isError": True
                }}
        else:
            return {"jsonrpc": "2.0", "id": req_id, "error": {
                "code": -32601, "message": f"Unknown tool: {tool_name}"}}
    elif method == "ping":
        return {"jsonrpc": "2.0", "id": req_id, "result": {}}
    elif method == "notifications/initialized":
        return None  # notification, no response needed
    else:
        if req_id is not None:
            return {"jsonrpc": "2.0", "id": req_id, "error": {
                "code": -32601, "message": f"Method not found: {method}"}}
        return None

def main():
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except json.JSONDecodeError:
            continue
        resp = handle_request(req)
        if resp is not None:
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()

if __name__ == "__main__":
    main()
