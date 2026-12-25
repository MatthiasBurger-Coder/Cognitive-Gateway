# Windows PowerShell 5.1 and later. No command strings supplied by hook input.
param([string]$Action)
$Arguments = @($args)
$ErrorActionPreference = 'Stop'
$watch = [Diagnostics.Stopwatch]::StartNew()
$hook = $Action -in @('UserPromptSubmit', 'PreToolUse')
$code = 2
$stage = 'startup'
try {
    $root = (Get-Item -LiteralPath "$PSScriptRoot/../..").FullName
    $sha = [Security.Cryptography.SHA256]::Create()
    $hash = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($root.ToLowerInvariant())))
    $id = 'cg-' + $hash.Replace('-','').Substring(0,20).ToLowerInvariant()
    $homeDir = Join-Path $env:LOCALAPPDATA "CognitiveGateway\$id"
    $env:CG_DESKTOP_ID = $id
    $env:CG_SECRET_DIR = $homeDir
    $env:CG_HOST_ROOT = $root
    if ($Action -ne 'prepare') {
        $docker = (Get-Command docker.exe -CommandType Application).Source
    }
    $compose = @('compose','--env-file',"$homeDir\compose.env",'-p',$id,'-f',"$root\compose.desktop.yaml")
    if ($hook) {
        $stage = $Action
        $limit = if ($Action -eq 'PreToolUse') { 3500 } else { 23000 }
        $seconds = if ($Action -eq 'PreToolUse') { 2 } else { 21 }
        $deadline = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() + $seconds
        $proc = New-Object Diagnostics.Process
        $proc.StartInfo = New-Object Diagnostics.ProcessStartInfo
        $proc.StartInfo.FileName = $docker
        $proc.StartInfo.Arguments = "exec -i $id-hooks-1 timeout -k 1 $seconds python3 -IB /opt/desktop/entry.py hook $Action $deadline"
        $proc.StartInfo.UseShellExecute = $false
        $proc.StartInfo.CreateNoWindow = $true
        $proc.StartInfo.RedirectStandardInput = $true
        $proc.StartInfo.RedirectStandardOutput = $true
        $proc.StartInfo.RedirectStandardError = $true
        if (!$proc.Start()) { throw 'transport' }
        try {
            $output = $proc.StandardOutput.ReadToEndAsync()
            $errors = $proc.StandardError.ReadToEndAsync()
            $copy = [Console]::OpenStandardInput().CopyToAsync($proc.StandardInput.BaseStream)
            if (!$copy.Wait([Math]::Max(0, $limit - [int]$watch.ElapsedMilliseconds))) { throw 'stdin' }
            $proc.StandardInput.Close()
            if (!$proc.WaitForExit([Math]::Max(0, $limit - [int]$watch.ElapsedMilliseconds))) { throw 'timeout' }
            if ($proc.ExitCode -ne 0) { throw 'blocked' }
            [Console]::Out.Write($output.Result)
            $code = 0
        } finally {
            if (!$proc.HasExited) { $proc.Kill() }
            $proc.Dispose()
        }
    } elseif ($Action -eq 'prepare') {
        $stage = 'prepare'
        [IO.Directory]::CreateDirectory($homeDir) | Out-Null
        $utf8 = New-Object Text.UTF8Encoding($false)
        if (Test-Path -LiteralPath "$homeDir\compose.env") {
            foreach ($name in 'admin','runtime') {
                if (!(Test-Path -LiteralPath "$homeDir\$name")) { throw 'restore credentials' }
            }
        }
        $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
        foreach ($name in 'admin','runtime','model') {
            $path = Join-Path $homeDir $name
            if (!(Test-Path -LiteralPath $path)) {
                $bytes = New-Object byte[] 32
                $rng.GetBytes($bytes)
                $stream = [IO.File]::Open($path, 'CreateNew', 'Write', 'None')
                try {
                    $hex = [BitConverter]::ToString($bytes).Replace('-','').ToLowerInvariant()
                    $stream.Write($utf8.GetBytes($hex),0,64)
                } finally { $stream.Dispose() }
            }
        }
        [IO.File]::WriteAllText("$homeDir\compose.env", '', $utf8)
        $hooks = @{}
        foreach ($kind in 'UserPromptSubmit','PreToolUse') {
            $budget = if ($kind -eq 'PreToolUse') { 5 } else { 25 }
            $cmd = 'powershell.exe -NoProfile -NonInteractive -File "' + $PSCommandPath + '" ' + $kind
            $hooks[$kind] = @(@{ hooks = @(@{type='command'; command=$cmd; timeout=$budget}) })
        }
        [IO.File]::WriteAllText("$homeDir\hooks.json", (@{hooks=$hooks} | ConvertTo-Json -Depth 8), $utf8)
        $tools = Get-Content -Raw -LiteralPath "$root\operations\codex\desktop-tools.json" | ConvertFrom-Json
        $enabledTools = ConvertTo-Json -InputObject @($tools) -Compress
        $toml = @"
[mcp_servers.cognitive_gateway]
command = "docker.exe"
args = ["exec","-i","$id-codex-1","python3","-IB","/opt/desktop/entry.py","mcp"]
env_vars = []
startup_timeout_sec = 10
tool_timeout_sec = 35
enabled_tools = $enabledTools
"@
        [IO.File]::WriteAllText("$homeDir\config.toml", $toml, $utf8)
        Write-Output $homeDir
        $code = 0
    } elseif ($Action -eq 'start') {
        & $docker @compose build hooks pi verify
        if ($LASTEXITCODE) { throw 'build' }
        $stage = 'database'
        & $docker @compose up -d --wait --wait-timeout 90 postgres
        if ($LASTEXITCODE) { throw 'database' }
        & $docker @compose exec -T postgres bash /deploy/migrate.sh
        if ($LASTEXITCODE) { throw 'migration' }
        $stage = 'admission'
        & $docker @compose up -d --force-recreate --wait --wait-timeout 90 hooks codex
        $code = $LASTEXITCODE
    } elseif ($Action -eq 'verify') {
        $stage = 'database'
        & $docker @compose exec -T postgres pg_isready -t 3 -q -h 127.0.0.1 -U cognitive_gateway
        if ($LASTEXITCODE) { throw 'database' }
        $stage = 'verify'
        & $docker @compose run --rm -T --no-deps verify verify @Arguments
        $code = $LASTEXITCODE
    } elseif ($Action -eq 'pi') {
        $stage = 'pi'
        & $docker @compose run --rm pi pi @Arguments
        $code = $LASTEXITCODE
    } elseif ($Action -eq 'model') {
        $stage = 'model'
        $env:CG_MODEL_TOKEN_FILE = Join-Path $homeDir 'model'
        & $docker @compose -f "$root\compose.model.yaml" -f "$root\compose.desktop.model.yaml" @Arguments
        $code = $LASTEXITCODE
    } elseif ($Action -eq 'compose') {
        $stage = 'compose'
        & $docker @compose @Arguments
        $code = $LASTEXITCODE
    } else { throw 'unknown action' }
} catch {
    [Console]::Error.WriteLine('CG command denied or unavailable.')
} finally {
    [Console]::Error.WriteLine("CG stage=$stage elapsed_ms=$($watch.ElapsedMilliseconds) status=$code")
}
exit $code
