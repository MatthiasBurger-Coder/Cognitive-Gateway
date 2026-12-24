# Run after desktop.ps1 start. Uses the same transport as the generated hooks.
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath "$PSScriptRoot/../..").FullName
$script = "$root\operations\desktop\desktop.ps1"
$session = [guid]::NewGuid().ToString()
function Test-GatewayDecision([string]$kind, [string]$turn, [int]$expected, [string]$prompt = '') {
    $event = @{hook_event_name=$kind; session_id=$session; turn_id=$turn; cwd=$root}
    if ($kind -eq 'UserPromptSubmit') { $event.prompt = $prompt }
    $limit = if ($kind -eq 'PreToolUse') { 5000 } else { 25000 }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $response = ($event | ConvertTo-Json -Compress) |
        powershell.exe -NoProfile -NonInteractive -File $script $kind
    $code = $LASTEXITCODE
    $elapsed = $timer.ElapsedMilliseconds
    Write-Output "$kind turn=$turn status=$code elapsed_ms=$elapsed"
    if ($code -ne $expected -or $elapsed -ge $limit) { throw 'Unexpected hook status or deadline' }
    if ($prompt -eq 'CG: inspect workspace dependencies') {
        $context = ($response | ConvertFrom-Json).hookSpecificOutput.additionalContext
        if ($context -notlike 'CG inspection approved*') { throw 'Missing approval' }
    }
}
Test-GatewayDecision PreToolUse missing 2
Test-GatewayDecision UserPromptSubmit ordinary 0 'Hello'
Test-GatewayDecision PreToolUse ordinary 0
Test-GatewayDecision UserPromptSubmit explicit 0 'CG: inspect workspace dependencies'
Test-GatewayDecision PreToolUse explicit 2
Test-GatewayDecision PreToolUse ordinary 2
Test-GatewayDecision UserPromptSubmit denied 2 'CG: unsupported'
Test-GatewayDecision PreToolUse denied 2
Test-GatewayDecision UserPromptSubmit denied 2 'Hello'
& $script pi mcp list
if ($LASTEXITCODE) { throw 'Pi process failed' }
& $script verify plan python:architecture test_dependencies
if ($LASTEXITCODE) { throw 'Plan failed' }
& $script verify run python:architecture test_dependencies
if ($LASTEXITCODE) { throw 'Suite failed' }
