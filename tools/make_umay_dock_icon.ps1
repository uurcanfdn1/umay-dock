param(
    [string]$ProjectRoot = (Split-Path $PSScriptRoot -Parent)
)

# Recreate the Windows multi-resolution ICO from the user-approved original.
# Only the WHITE CANVAS EXTERIOR is removed; the enclosed white "U" and cog
# remain opaque. The image is not redesigned or otherwise recolored.
$ErrorActionPreference = 'Stop'
$source = Join-Path $ProjectRoot 'assets\branding\umay-dock-icon-approved-original.png'
$png = Join-Path $ProjectRoot 'assets\umay-dock-logo.png'
$ico = Join-Path $ProjectRoot 'assets\umay-dock.ico'
if (-not (Test-Path -LiteralPath $source)) {
    throw "Approved source image missing: $source"
}

$code = @'
using System;
using System.IO;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class UmayDockIconMaker {
    private static void MarkExterior(
        int x, int y, int w, int h, int stride, byte[] data,
        bool[] outside, int[] queue, ref int tail) {
        if (x < 0 || y < 0 || x >= w || y >= h) return;
        int key = y * w + x;
        if (outside[key]) return;
        int p = y * stride + x * 4;
        // Bright connected pixels starting from the image edge are canvas,
        // whereas the internal white U/cog is separated by the navy tile.
        if (data[p] < 180 || data[p + 1] < 180 || data[p + 2] < 180) return;
        outside[key] = true;
        queue[tail++] = key;
    }

    public static void Make(string sourcePath, string pngPath, string icoPath) {
        using (Bitmap input = new Bitmap(sourcePath)) {
            int w = input.Width, h = input.Height;
            if (w != h || w < 256) throw new Exception("Expected square approved PNG >= 256px.");
            using (Bitmap image = new Bitmap(w, h, PixelFormat.Format32bppArgb)) {
                using (Graphics canvas = Graphics.FromImage(image)) {
                    canvas.DrawImage(input, 0, 0, w, h);
                }
                Rectangle area = new Rectangle(0, 0, w, h);
                BitmapData locked = image.LockBits(area, ImageLockMode.ReadWrite, PixelFormat.Format32bppArgb);
                try {
                    int stride = locked.Stride;
                    if (stride < 0) throw new Exception("Unexpected bottom-up bitmap.");
                    byte[] rgba = new byte[stride * h];
                    Marshal.Copy(locked.Scan0, rgba, 0, rgba.Length);
                    bool[] outside = new bool[w * h];
                    int[] queue = new int[w * h];
                    int tail = 0;
                    for (int x = 0; x < w; ++x) {
                        MarkExterior(x, 0, w, h, stride, rgba, outside, queue, ref tail);
                        MarkExterior(x, h - 1, w, h, stride, rgba, outside, queue, ref tail);
                    }
                    for (int y = 1; y < h - 1; ++y) {
                        MarkExterior(0, y, w, h, stride, rgba, outside, queue, ref tail);
                        MarkExterior(w - 1, y, w, h, stride, rgba, outside, queue, ref tail);
                    }
                    for (int head = 0; head < tail; ++head) {
                        int key = queue[head], x = key % w, y = key / w;
                        MarkExterior(x - 1, y, w, h, stride, rgba, outside, queue, ref tail);
                        MarkExterior(x + 1, y, w, h, stride, rgba, outside, queue, ref tail);
                        MarkExterior(x, y - 1, w, h, stride, rgba, outside, queue, ref tail);
                        MarkExterior(x, y + 1, w, h, stride, rgba, outside, queue, ref tail);
                    }
                    if (tail < 1000) throw new Exception("External white canvas was not detected.");
                    for (int y = 0; y < h; ++y) {
                        for (int x = 0; x < w; ++x) {
                            int key = y * w + x, p = y * stride + x * 4;
                            if (outside[key]) {
                                rgba[p] = 0; rgba[p+1] = 0; rgba[p+2] = 0; rgba[p+3] = 0;
                                continue;
                            }
                            // Recover antialias opacity at the tile's white-matted
                            // outer edge, but leave the white internal design intact.
                            bool edge = (x > 0 && outside[key - 1]) ||
                                (x + 1 < w && outside[key + 1]) ||
                                (y > 0 && outside[key - w]) ||
                                (y + 1 < h && outside[key + w]);
                            int red = rgba[p + 2];
                            if (edge && red > 30) {
                                int alpha = Math.Max(0, Math.Min(255,
                                    (int)Math.Round((255.0 - red) * 255.0 / 245.0)));
                                if (alpha > 0) {
                                    for (int channel = 0; channel < 3; ++channel) {
                                        int unmatte = (int)Math.Round(
                                            (rgba[p + channel] - (255.0 - alpha)) * 255.0 / alpha);
                                        rgba[p + channel] = (byte)Math.Max(0, Math.Min(255, unmatte));
                                    }
                                }
                                rgba[p + 3] = (byte)alpha;
                            } else {
                                rgba[p + 3] = 255;
                            }
                        }
                    }
                    Marshal.Copy(rgba, 0, locked.Scan0, rgba.Length);
                } finally { image.UnlockBits(locked); }
                image.Save(pngPath, ImageFormat.Png);

                int[] sizes = {16, 24, 32, 48, 64, 128, 256};
                List<byte[]> frames = new List<byte[]>();
                foreach (int size in sizes) {
                    using (Bitmap resized = new Bitmap(size, size, PixelFormat.Format32bppArgb)) {
                        using (Graphics g = Graphics.FromImage(resized)) {
                            g.Clear(Color.Transparent);
                            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                            g.SmoothingMode = SmoothingMode.HighQuality;
                            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                            g.DrawImage(image, 0, 0, size, size);
                        }
                        using (MemoryStream ms = new MemoryStream()) {
                            resized.Save(ms, ImageFormat.Png);
                            frames.Add(ms.ToArray());
                        }
                    }
                }
                using (FileStream fs = File.Create(icoPath))
                using (BinaryWriter bw = new BinaryWriter(fs)) {
                    bw.Write((ushort)0);
                    bw.Write((ushort)1);
                    bw.Write((ushort)sizes.Length);
                    uint offset = (uint)(6 + 16 * sizes.Length);
                    for (int i = 0; i < sizes.Length; ++i) {
                        bw.Write((byte)(sizes[i] == 256 ? 0 : sizes[i]));
                        bw.Write((byte)(sizes[i] == 256 ? 0 : sizes[i]));
                        bw.Write((byte)0); bw.Write((byte)0);
                        bw.Write((ushort)1);
                        bw.Write((ushort)32);
                        bw.Write((uint)frames[i].Length);
                        bw.Write(offset);
                        offset += (uint)frames[i].Length;
                    }
                    foreach (byte[] frame in frames) bw.Write(frame);
                }
            }
        }
    }
}
'@

Add-Type -TypeDefinition $code -ReferencedAssemblies 'System.Drawing.dll'
[UmayDockIconMaker]::Make($source, $png, $ico)
Write-Host "PNG: $png"
Write-Host "ICO: $ico"
Write-Host 'ICO sizes: 16, 24, 32, 48, 64, 128, 256'
