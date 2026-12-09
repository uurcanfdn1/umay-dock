$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot
$source = Join-Path $root 'assets\gnome-wallpapers-source'
$destination = Join-Path $root 'assets\gnome-wallpapers'
New-Item -ItemType Directory -Path $destination -Force | Out-Null

$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
if (-not (Test-Path -LiteralPath $edge)) { throw 'Microsoft Edge not found for SVG rendering' }
$scratch = Join-Path $env:TEMP 'Umay-Gnome-Wallpaper-Render'
New-Item -ItemType Directory -Path $scratch -Force | Out-Null

function Export-CroppedJpeg([string]$inputFile, [string]$outputFile, [int]$width, [int]$height, [long]$quality) {
    $image = [System.Drawing.Image]::FromFile($inputFile)
    try {
        $bmp = New-Object System.Drawing.Bitmap($width, $height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
        try {
            $graphics = [System.Drawing.Graphics]::FromImage($bmp)
            try {
                $graphics.Clear([System.Drawing.Color]::Black)
                $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
                $aspect = $width / [double]$height
                $sourceWidth = [double]$image.Width
                $sourceHeight = [double]$image.Height
                if (($sourceWidth / $sourceHeight) -gt $aspect) {
                    $cropWidth = $sourceHeight * $aspect
                    $cropHeight = $sourceHeight
                } else {
                    $cropWidth = $sourceWidth
                    $cropHeight = $sourceWidth / $aspect
                }
                $srcRect = New-Object System.Drawing.RectangleF([float](($sourceWidth - $cropWidth) / 2), [float](($sourceHeight - $cropHeight) / 2), [float]$cropWidth, [float]$cropHeight)
                $dstRect = New-Object System.Drawing.RectangleF([float]0, [float]0, [float]$width, [float]$height)
                $graphics.DrawImage($image, $dstRect, $srcRect, [System.Drawing.GraphicsUnit]::Pixel)
            } finally { $graphics.Dispose() }
            $codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq 'image/jpeg' } | Select-Object -First 1
            $parameters = New-Object System.Drawing.Imaging.EncoderParameters(1)
            try {
                $parameters.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality, $quality)
                $bmp.Save($outputFile, $codec, $parameters)
            } finally { $parameters.Dispose() }
        } finally { $bmp.Dispose() }
    } finally { $image.Dispose() }
}

foreach ($name in @('adwaita-l','adwaita-d','blobs-l','blobs-d','morphogenesis-l','morphogenesis-d')) {
    $jpg = Join-Path $source ($name + '.jpg')
    $svg = Join-Path $source ($name + '.svg')
    $inputFile = $jpg
    if (Test-Path -LiteralPath $svg) {
        $html = Join-Path $source 'svg-preview.html'
        $svgName = $name + '.svg'
        $markup = '<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;padding:0;width:100%;height:100%;overflow:hidden;background:#141923}img{width:100vw;height:100vh;object-fit:cover;display:block}</style></head><body><img src="' + $svgName + '"></body></html>'
        [System.IO.File]::WriteAllText($html, $markup, [System.Text.Encoding]::UTF8)
        $inputFile = Join-Path $scratch ($name + '.png')
        $url = ([System.Uri]$html).AbsoluteUri
        $args = @('--headless=new','--disable-gpu','--hide-scrollbars','--no-first-run','--disable-extensions','--window-size=2560,1440',('--user-data-dir="'+(Join-Path $scratch '_edge_svg_profile')+'"'),('--screenshot="'+$inputFile+'"'),('"'+$url+'"'))
        $p = Start-Process -FilePath $edge -ArgumentList $args -WindowStyle Hidden -PassThru -Wait
        if ($p.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $inputFile)) {throw ('SVG rendering failed: '+$name)}
    } elseif (-not (Test-Path -LiteralPath $jpg)) { throw ('Missing source: '+$name) }
    $full = Join-Path $destination ($name + '.jpg')
    $thumbnail = Join-Path $destination ($name + '-thumb.jpg')
    Export-CroppedJpeg $inputFile $full 2560 1440 90
    Export-CroppedJpeg $full $thumbnail 268 200 88
    $im = [System.Drawing.Image]::FromFile($full)
    try { Write-Output ('Created '+$name+' '+$im.Width+'x'+$im.Height+' '+(Get-Item $full).Length+' bytes') }
    finally { $im.Dispose() }
}
