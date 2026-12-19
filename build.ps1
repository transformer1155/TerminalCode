# TerminalCode build helper: puts the portable MinGW (required by the
# tree-sitter grammar crates) on PATH, then runs any cargo command.
# Usage: .\build.ps1 test | .\build.ps1 release | .\build.ps1 check
param([string]$Task = "release")
$env:PATH = "E:\tools\mingw64\bin;$env:PATH"
switch ($Task) {
    "test"    { cargo test @args }
    "release" { cargo build --release @args }
    "check"   { cargo check @args }
    default   { cargo $Task @args }
}