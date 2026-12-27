# Windows PowerShell 5.1, .NET Framework. No user text is executed as script.
# Start in a dedicated child so no other process started by the desktop can
# inherit either of the two Chromium CDP handles.
$ErrorActionPreference = 'Stop'
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = $env:DESKTOP_BROWSER_PROGRAM
$start.Arguments = $env:DESKTOP_BROWSER_ARGUMENTS
[Environment]::SetEnvironmentVariable('DESKTOP_BROWSER_PROGRAM', $null)
[Environment]::SetEnvironmentVariable('DESKTOP_BROWSER_ARGUMENTS', $null)
$start.UseShellExecute = $false
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$inherit = [IO.HandleInheritability]::Inheritable
$commands = [IO.Pipes.AnonymousPipeServerStream]::new([IO.Pipes.PipeDirection]::Out, $inherit)
$results = [IO.Pipes.AnonymousPipeServerStream]::new([IO.Pipes.PipeDirection]::In, $inherit)
try {
    $start.Arguments = '--remote-debugging-io-pipes=' + $commands.GetClientHandleAsString() + ',' + $results.GetClientHandleAsString() + ' ' + $start.Arguments
    $browser = [Diagnostics.Process]::Start($start)
    $commands.DisposeLocalCopyOfClientHandle()
    $results.DisposeLocalCopyOfClientHandle()
    $browser.StandardInput.Close()
    $logs = $browser.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    $output = $browser.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
    $rx = $results.CopyToAsync([Console]::OpenStandardOutput())
    $tx = [Console]::OpenStandardInput().CopyToAsync($commands)
    while (-not $browser.WaitForExit(100)) {
        if ($tx.IsCompleted -or $rx.IsCompleted) {
            $commands.Dispose()
            $browser.WaitForExit()
            break
        }
    }
    [void]$rx.Wait(500)
    exit $browser.ExitCode
} finally {
    $commands.Dispose()
    $results.Dispose()
}
