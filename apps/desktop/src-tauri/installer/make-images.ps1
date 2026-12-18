# Renders the NSIS installer artwork (dark, blue glow, like the app). Run: powershell -File make-images.ps1
Add-Type -AssemblyName System.Drawing
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$icon = [System.Drawing.Image]::FromFile((Join-Path $here "..\icons\128x128.png"))

function New-Art([int]$w, [int]$h, [string]$out, [bool]$sidebar) {
    $bmp = New-Object System.Drawing.Bitmap $w, $h, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = "AntiAlias"; $g.InterpolationMode = "HighQualityBicubic"; $g.TextRenderingHint = "AntiAliasGridFit"
    $g.Clear([System.Drawing.Color]::FromArgb(5, 7, 12))
    # soft blue glow from the top left
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $r = [Math]::Max($w, $h) * 1.1
    $path.AddEllipse(-$r * 0.55, -$r * 0.55, $r, $r)
    $pg = New-Object System.Drawing.Drawing2D.PathGradientBrush $path
    $pg.CenterColor = [System.Drawing.Color]::FromArgb(80, 124, 92, 255)
    $pg.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 124, 92, 255))
    $g.FillRectangle($pg, 0, 0, $w, $h)
    # grain
    $rnd = New-Object System.Random 7
    for ($i = 0; $i -lt ($w * $h / 6); $i++) {
        $x = $rnd.Next($w); $y = $rnd.Next($h); $c = $bmp.GetPixel($x, $y); $d = $rnd.Next(-6, 7)
        $bmp.SetPixel($x, $y, [System.Drawing.Color]::FromArgb(
            [Math]::Min(255, [Math]::Max(0, $c.R + $d)), [Math]::Min(255, [Math]::Max(0, $c.G + $d)), [Math]::Min(255, [Math]::Max(0, $c.B + $d))))
    }
    $white = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(232, 236, 243))
    $muted = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(127, 136, 153))
    $blue = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(167, 139, 250))
    if ($sidebar) {
        $g.DrawImage($icon, 24, 40, 48, 48)
        $f = New-Object System.Drawing.Font "Segoe UI Semibold", 17
        $g.DrawString("re", $f, $white, 20, 100)
        $sz = $g.MeasureString("re", $f)
        $g.DrawString("fract", $f, $blue, 20 + $sz.Width - 9, 100)
        $s = New-Object System.Drawing.Font "Segoe UI", 8.5
        $g.DrawString("Convert, compress,`ndownload and`nmuch more.`n`nAll locally on your PC.`nNo account needed.", $s, $muted, (New-Object System.Drawing.RectangleF 23, 136, 136, 110))
    } else {
        $g.DrawImage($icon, $w - 46, 12, 32, 32)
    }
    $bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Bmp)
    $g.Dispose(); $bmp.Dispose()
}

New-Art 164 314 (Join-Path $here "sidebar.bmp") $true
