$c = Get-Content src\mcp.rs -Raw
$start = $c.IndexOf("impl McpService {")
$text = $c.Substring($start)
$open = 1
for ($i=15; $i -lt $text.Length; $i++) {
    $ch = $text[$i]
    if ($ch -eq "{") { $count++ }
    elseif ($ch -eq "}") { $count--; if ($count -eq 0) { $msg = "End at relative " + $i + ": " + $text.Substring($i-20, 50); Write-Host $msg; break } }
}
"Done"