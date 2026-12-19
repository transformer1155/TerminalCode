"""Example plugin: web search via DuckDuckGo.
Drop this file in mcp/plugins/ and the MCP server picks it up automatically.
Provides: web_search, web_fetch tools for the agent.
"""
import json
import subprocess

TOOLS = [
    {
        "name": "web_search",
        "description": "Search the web using DuckDuckGo. Returns search result titles and URLs.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Search query"}
            },
            "required": ["query"]
        }
    },
    {
        "name": "web_fetch",
        "description": "Fetch a URL and return its text content (HTML stripped).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "url": {"type": "string", "description": "URL to fetch"}
            },
            "required": ["url"]
        }
    },
]


def handle_web_search(args):
    query = args.get("query", "")
    output = subprocess.run(
        ["curl", "-s", "-L", "-m", "15",
         "-H", "User-Agent: Mozilla/5.0",
         f"https://html.duckduckgo.com/html/?q={query}"],
        capture_output=True, text=True, timeout=20
    )
    # Extract result links
    import re
    results = []
    for m in re.finditer(r'<a[^>]*class="result__a"[^>]*href="([^"]*)"[^>]*>(.*?)</a>', output.stdout):
        url = m.group(1)
        title = re.sub(r'<[^>]+>', '', m.group(2))
        results.append(f"• {title}\n  {url}")
    if not results:
        return "No results found"
    return "\n".join(results[:10])


def handle_web_fetch(args):
    url = args.get("url", "")
    output = subprocess.run(
        ["curl", "-s", "-L", "-m", "30", "--compressed", url],
        capture_output=True, text=True, timeout=35
    )
    # Strip HTML tags
    html = output.stdout
    import re
    text = re.sub(r'<script[^>]*>.*?</script>', '', html, flags=re.DOTALL | re.IGNORECASE)
    text = re.sub(r'<style[^>]*>.*?</style>', '', text, flags=re.DOTALL | re.IGNORECASE)
    text = re.sub(r'<[^>]+>', ' ', text)
    text = re.sub(r'\s+', ' ', text).strip()
    return text[:8000] if len(text) > 8000 else text


HANDLERS = {
    "web_search": handle_web_search,
    "web_fetch": handle_web_fetch,
}