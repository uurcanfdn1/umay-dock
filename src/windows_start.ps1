Add-Type @'
using System;
using System.Security.Cryptography;
using System.Text;
public static class StartLayoutReader {
  sealed class Mt {
    readonly uint[] values=new uint[624]; int index=624;
    public Mt(uint seed){ values[0]=seed; for(int i=1;i<624;i++) values[i]=unchecked(1812433253u*(values[i-1]^(values[i-1]>>30))+(uint)i); }
    public uint Next(){
      if(index==624){for(int i=0;i<624;i++){var v=(values[i]&0x80000000u)|(values[(i+1)%624]&0x7fffffffu);values[i]=values[(i+397)%624]^(v>>1)^((v&1)==0?0u:0x9908b0dfu);}index=0;}
      var x=values[index++];x^=x>>11;x^=(x<<7)&0x9d2c5680u;x^=(x<<15)&0xefc60000u;return x^(x>>18);
    }
  }
  static byte[] Text(uint seed,int count){
    var mt=new Mt(seed); uint n; do{n=mt.Next();}while(n/1001>0x417873);
    for(uint i=0;i<n%1001;i++) mt.Next();
    var arr=new byte[count];for(int i=0;i<count;i++){do{n=mt.Next();}while(n/96>0x2aaaaa9);arr[i]=(byte)(32+n%96);}return arr;
  }
  public static string Decode(byte[] data){
    if(data==null || data.Length<572 || data.Length>1048576
        || BitConverter.ToUInt64(data,0)!=0x1b4dfc014be17ae2ul
        || BitConverter.ToUInt64(data,16)!=0x49b15b00475f5a4eul
        || BitConverter.ToUInt64(data,24)!=0x5ef98490af925c8aul)
      throw new FormatException("Unknown Start layout version.");
    var a=BitConverter.ToUInt32(data,32);var b=BitConverter.ToUInt32(data,36);
    var len=BitConverter.ToInt32(data,40)-512;
    if(len<=0 || (len&15)!=0 || len+556!=data.Length) throw new FormatException("Invalid Start layout length.");
    var pos=44+(int)(new Mt(a^0xaf4d97u).Next()&511);
    var mt=new Mt(a^b^0x3b21d91eu);
    var k=mt.Next(); uint r;do{r=mt.Next();}while(r/65>=uint.MaxValue/65&&uint.MaxValue%65!=64);
    var key=Text(k,32);var iv=Text(mt.Next(),16);
    using(var cipher=Aes.Create()){
      cipher.Key=key;cipher.IV=iv;
      using (var decryptor=cipher.CreateDecryptor())
        return Encoding.UTF8.GetString(decryptor.TransformFinalBlock(data,pos,len));
    }
  }
}
'@

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Start'
$before = (Get-ItemProperty -LiteralPath $key -Name Config -ErrorAction SilentlyContinue).Config
$path = Join-Path ([IO.Path]::GetTempPath()) ('kenar-start-' + [Guid]::NewGuid() + '.json')
try {
    Export-StartLayout -Path $path
    $layout = Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json
    $targets = @($layout.pinnedList | ForEach-Object {
        if ($_.desktopAppLink) {
            [Environment]::ExpandEnvironmentVariables($_.desktopAppLink)
        } elseif ($_.packagedAppId) {
            'shell:AppsFolder\' + $_.packagedAppId
        } elseif ($_.desktopAppId) {
            'shell:AppsFolder\' + $_.desktopAppId
        }
    })
    $native = @()
    try {
        $after = (Get-ItemProperty -LiteralPath $key -Name Config -ErrorAction SilentlyContinue).Config
        if ($before -and $after -and [Convert]::ToBase64String($before) -ceq [Convert]::ToBase64String($after)) {
            $data = [StartLayoutReader]::Decode($before) | ConvertFrom-Json
            $native = @($data.pinnedList | ForEach-Object {
                $item = $_
                if ($item.pinType -eq 2 -and $item.id -and $item.items) {
                    $name = if ($item.name) { $item.name } else { 'Grup' }
                    $item.items | ForEach-Object { [pscustomobject]@{id=$_.id;group=@{id=$item.id;name=$name}} }
                } else {
                    [pscustomobject]@{id=$item.id;group=$null}
                }
            })
        }
    } catch {}
    $matches = $native.Count -eq $targets.Count
    if ($matches) {
        for ($i=0; $i -lt $targets.Count; $i++) {
            if ($native[$i].id -like 'P~*' -and $targets[$i] -ne ('shell:AppsFolder\' + $native[$i].id.Substring(2))) {
                $matches = $false
                break
            }
        }
    }
    $pins = @(for ($i=0; $i -lt $targets.Count; $i++) {
        [pscustomobject]@{target=$targets[$i];group=if ($matches) { $native[$i].group } else { $null }}
    })
    ConvertTo-Json -InputObject $pins -Depth 4 -Compress
} finally {
    Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
}
