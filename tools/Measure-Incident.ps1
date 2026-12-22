# Exercise the installed binary and include both controller and renderer.
[CmdletBinding()]
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\incident.exe'),
    [string]$Video = (Join-Path $PSScriptRoot '..\portable\Tides.mp4'),
    [ValidateRange(10,600)][int]$ActiveSeconds = 15
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$Video = (Resolve-Path -LiteralPath $Video).Path
if (-not ('IncidentProbe' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class IncidentProbe {
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessMemory {
        public uint size, faults;
        public UIntPtr peakWS, ws, peakPaged, paged, peakNonPaged, nonPaged;
        public UIntPtr pagefile, peakPagefile, privateBytes, privateWS;
        public ulong shared;
    }
    [DllImport("psapi.dll")]
    static extern bool GetProcessMemoryInfo(IntPtr process, out ProcessMemory counters, int size);
    public static long PrivateWS(IntPtr process) {
        ProcessMemory memory;
        if (!GetProcessMemoryInfo(process, out memory, Marshal.SizeOf(typeof(ProcessMemory))))
            throw new InvalidOperationException("Windows process counters unavailable");
        return (long)memory.privateWS.ToUInt64();
    }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr FindWindow(string name, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern int GetWindowText(IntPtr h, StringBuilder title, int n);
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")]
    public static extern IntPtr GetWindowLongPtrW(IntPtr h, int index);
    public static IntPtr Window() { return FindWindow("TheWallpaperIncident.Controller", null); }
    public static int RendererId() {
        uint pid;
        GetWindowThreadProcessId(FindWindow("TheWallpaperIncident.Renderer", null), out pid);
        return (int)pid;
    }
    public static string Status(int id) {
        IntPtr h = Window();
        uint pid;
        GetWindowThreadProcessId(h, out pid);
        if (id != pid) return "";
        var text = new StringBuilder(128);
        GetWindowText(h, text, 128);
        return text.ToString();
    }
}
"@
}
if ([IncidentProbe]::Window() -ne [IntPtr]::Zero) {
    throw 'Exit The Wallpaper Incident before benchmarking.'
}
function Wait-IncidentState([string]$State) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($player.HasExited) { throw "The Wallpaper Incident exited with code $($player.ExitCode)." }
        $status = [IncidentProbe]::Status($player.Id)
        if ($status.EndsWith($State)) { return }
        Start-Sleep -Milliseconds 100
    } while ($timer.Elapsed.TotalSeconds -lt 25)
    throw "Timed out waiting for $State. Last status was '$status'."
}

function Send-IncidentCommand([string]$Command) {
    if (-not $player.HasExited -and [IncidentProbe]::Status($player.Id)) {
        Start-Process -FilePath $Exe -ArgumentList $Command -WindowStyle Hidden -Wait
    }
}

function Measure-IncidentPhase([string]$Phase, [string]$State, [int]$Seconds) {
    $rendererId = [IncidentProbe]::RendererId()
    if (($State -eq 'Sleeping') -ne ($rendererId -eq 0)) {
        throw "Unexpected renderer lifetime during $Phase."
    }
    $processes = @($player)
    if ($rendererId) { $processes += Get-Process -Id $rendererId }
    $startCpu = 0
    foreach ($item in $processes) {
        $item.Refresh()
        $startCpu += $item.TotalProcessorTime.TotalSeconds
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $privateSum = $residentSum = $privateWorking = $peak = $loops = 0
    $initial = $last = [IncidentProbe]::GetWindowLongPtrW([IncidentProbe]::Window(), -21).ToInt64()
    $moved = $false
    for ($i = 0; $i -lt $Seconds; $i++) {
        Start-Sleep -Seconds 1
        if (-not [IncidentProbe]::Status($player.Id).EndsWith($State) -or [IncidentProbe]::RendererId() -ne $rendererId) {
            throw "Player left the expected $State state during $Phase."
        }
        $private = $endCpu = 0
        foreach ($item in $processes) {
            $item.Refresh()
            $private += $item.PrivateMemorySize64
            $residentSum += $item.WorkingSet64
            $privateWorking += [IncidentProbe]::PrivateWS($item.Handle)
            $endCpu += $item.TotalProcessorTime.TotalSeconds
        }
        $privateSum += $private
        $peak = [Math]::Max([long]$peak, $private)
        $now = [IncidentProbe]::GetWindowLongPtrW([IncidentProbe]::Window(), -21).ToInt64()
        if ($now -lt $last) { $loops++ }
        if ($now -ne $last) { $moved = $true }
        $last = $now
    }
    $cpu = ($endCpu - $startCpu) * 100 / $timer.Elapsed.TotalSeconds
    if (($State -eq 'Playing') -ne $moved) { throw "Unexpected playback clock behavior during $Phase." }
    [pscustomobject]@{
        Phase = $Phase
        PrivateWSMiB = [math]::Round($privateWorking / $Seconds / 1MB, 2)
        PrivateMiB = [math]::Round($privateSum / $Seconds / 1MB, 2)
        PeakPrivateMiB = [math]::Round($peak / 1MB, 2)
        WorkingSetMiB = [math]::Round($residentSum / $Seconds / 1MB, 2)
        CPUPercent = [math]::Round($cpu / [Environment]::ProcessorCount, 3)
        OneCorePercent = [math]::Round($cpu, 2)
        StartMs = $initial
        EndMs = $last
        Wraps = $loops
    }
}
$startup = [Diagnostics.Stopwatch]::StartNew()
$player = Start-Process -FilePath $Exe -ArgumentList @('--keep-playing', ('"' + $Video + '"')) -WindowStyle Hidden -PassThru
try {
    Wait-IncidentState 'Playing'
    Write-Host ("Ready in about {0} ms. File size {1} bytes. {2} logical processors." -f
        $startup.ElapsedMilliseconds, (Get-Item -LiteralPath $Exe).Length, [Environment]::ProcessorCount)
    Start-Sleep -Seconds 2
    Measure-IncidentPhase 'Active' 'Playing' $ActiveSeconds
    Send-IncidentCommand '--pause'
    Wait-IncidentState 'Paused'
    Start-Sleep -Milliseconds 250
    Measure-IncidentPhase 'Paused' 'Paused' 1
    Wait-IncidentState 'Sleeping'
    Start-Sleep -Seconds 2
    Measure-IncidentPhase 'Sleeping' 'Sleeping' 6
    Send-IncidentCommand '--resume'
    Wait-IncidentState 'Playing'
    Start-Sleep -Seconds 1
    Measure-IncidentPhase 'Resumed' 'Playing' 5
}
finally {
    Send-IncidentCommand '--exit'
    if (-not $player.WaitForExit(5000)) {
        $player.Kill()
        throw 'The benchmark player did not shut down cleanly.'
    }
    if ($player.ExitCode -ne 0) { throw "Player exited with code $($player.ExitCode)." }
}
