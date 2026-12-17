# Goes through the demo with a fake Discord and takes pictures of the screen,
# so that somebody without Windows can see how the program looks there.
#
#   cargo build -p freephoenix --example demo
#   packaging\windows\demo.ps1 -Output target\pictures
#
# The places to click belong to a window of this size at a scale of 100 %.
param(
    [string]$Demo = 'target\debug\examples\demo.exe',
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$null = New-Item -ItemType Directory -Force $Output
$Output = (Resolve-Path $Output).Path

$info = [System.Diagnostics.ProcessStartInfo]::new((Resolve-Path $Demo).Path)
$info.UseShellExecute = $false
$info.RedirectStandardInput = $true
$info.StandardInputEncoding = [System.Text.UTF8Encoding]::new($false)
$info.Environment['GPUI_KIT_DRIVER'] = 'stdin'
$info.Environment['GPUI_KIT_DRIVER_SIZE'] = '1000x680'
$process = [System.Diagnostics.Process]::Start($info)

function Send([string[]]$Commands) {
    foreach ($command in $Commands) {
        $process.StandardInput.WriteLine($command)
        $process.StandardInput.Flush()
        Start-Sleep -Milliseconds 700
    }
}

function Save-Screen([string]$Name) {
    Start-Sleep -Milliseconds 1000
    if ($process.HasExited) { throw "The demo stopped before '$Name': $($process.ExitCode)" }
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($picture)
    $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $picture.Save((Join-Path $Output "$Name.png"))
    $graphics.Dispose()
    $picture.Dispose()
}

$field = 'click 600 649'
$file = Join-Path $Output 'note.txt'
Set-Content $file 'hello'
try {
    Start-Sleep -Seconds 6
    Send 'click 180 208'; Save-Screen '01-formatting'
    Send 'click 180 240'; Save-Screen '02-pictures'
    Send 'click 180 272'; Save-Screen '03-emoji'
    Send 'click 960 649'; Save-Screen '04-emoji-list'
    Send 'key escape', $field, 'type Привет @'; Save-Screen '05-mentions'
    Send 'key enter', 'key enter'; Save-Screen '06-sent'

    $files = [System.Collections.Specialized.StringCollection]::new()
    $null = $files.Add($file)
    [System.Windows.Forms.Clipboard]::SetFileDropList($files)
    Send $field, 'key ctrl-v'; Save-Screen '07-pasted-file'
    Send 'key enter'
    $picture = [System.Drawing.Image]::FromFile((Join-Path $Output '02-pictures.png'))
    [System.Windows.Forms.Clipboard]::SetImage($picture)
    $picture.Dispose()
    # The picture becomes a PNG file first.
    Send $field, 'key ctrl-v'; Start-Sleep -Seconds 3; Save-Screen '08-pasted-picture'
    Send 'key enter'; Save-Screen '09-sent-files'

    Send 'click 180 304'; Save-Screen '10-forum'
    Send 'click 600 80'; Save-Screen '11-post'
    Send 'click 341 649'; Start-Sleep -Seconds 2; Save-Screen '12-file-dialog'
    [System.Windows.Forms.SendKeys]::SendWait($file + '{ENTER}')
    Start-Sleep -Seconds 2; Save-Screen '13-chosen-file'

    $process.StandardInput.WriteLine('quit')
    if (-not $process.WaitForExit(15000)) { throw 'The demo did not stop' }
    if ($process.ExitCode -ne 0) { throw "The demo failed: $($process.ExitCode)" }
}
finally {
    if (-not $process.HasExited) { $process.Kill() }
}
