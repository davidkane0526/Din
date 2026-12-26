# 对比 Din 和 Dction 改动前后的内存和画标注的速度。
# 用临时配置跑，不碰你自己的设置和历史；要先退出正在运行的 Din。
[CmdletBinding()]
param([string]$Output='',[int]$Rounds=2)
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
$here=Split-Path -Parent $MyInvocation.MyCommand.Path
if(-not $Output){$Output=Join-Path $here '对比结果.txt'}
while(Get-Process -Name din -ErrorAction SilentlyContinue){
 if($env:GITHUB_ACTIONS){throw 'Another Din process exists'}
 Write-Host '请先从托盘图标退出正在运行的 Din，然后按回车继续。' -ForegroundColor Yellow
 [void](Read-Host)
}
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class AppCompare {
 delegate bool EnumProc(IntPtr h,IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p,IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h,uint msg,IntPtr w,IntPtr l);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int t,uint f);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out RECT r);
 [DllImport("user32.dll")] static extern void keybd_event(byte vk,byte scan,uint flags,UIntPtr extra);
 [StructLayout(LayoutKind.Sequential)] struct RECT {public int L,T,R,B;}
 public static void Key(byte vk){keybd_event(vk,0,0,UIntPtr.Zero);keybd_event(vk,0,2,UIntPtr.Zero);}
 // Largest visible window of the process, or the one of a given class.
 public static IntPtr Find(uint pid,string name){
  IntPtr best=IntPtr.Zero;long area=0;
  EnumWindows(delegate(IntPtr h,IntPtr l){uint p;GetWindowThreadProcessId(h,out p);if(p!=pid||!IsWindowVisible(h))return true;
   if(!String.IsNullOrEmpty(name)){var c=new StringBuilder(128);GetClassNameW(h,c,128);if(c.ToString()!=name)return true;}
   RECT r;GetWindowRect(h,out r);long a=(long)(r.R-r.L)*(r.B-r.T);if(a>area){area=a;best=h;}return true;},IntPtr.Zero);
  return best;
 }
 public static string List(uint pid){var o=new StringBuilder();EnumWindows(delegate(IntPtr h,IntPtr l){uint p;GetWindowThreadProcessId(h,out p);if(p==pid){var c=new StringBuilder(128);GetClassNameW(h,c,128);o.Append(c+(IsWindowVisible(h)?" visible; ":" hidden; "));}return true;},IntPtr.Zero);return o.ToString();}
}
'@
$drivers='^(nvwgf2um|nvldumd|igd|igc|ati|amdxx|amdxc|amdihk|d3d10warp|vm3dum)'
function Mib($p){$p.Refresh();[Math]::Round($p.PrivateMemorySize64/1MB,1)}
function Mods($p){(@($p.Modules|ForEach-Object ModuleName|Where-Object{$_ -match $drivers}|Sort-Object -Unique) -join ' ')}
$work=Join-Path ([IO.Path]::GetTempPath()) ('AppCompare-'+[Guid]::NewGuid().ToString('N'));New-Item -ItemType Directory $work|Out-Null
function Start-App([string]$exe,[string]$arguments,[bool]$pipe=$false){
 $data=Join-Path $work ([Guid]::NewGuid().ToString('N'));New-Item -ItemType Directory "$data\Roaming\Din","$data\Local"|Out-Null
 [IO.File]::WriteAllText("$data\Roaming\Din\config.toml","auto_check_update = false`n")
 $si=New-Object Diagnostics.ProcessStartInfo;$si.FileName=(Resolve-Path -LiteralPath $exe).Path;$si.Arguments=$arguments;$si.UseShellExecute=$false;$si.WorkingDirectory=$data
 $si.EnvironmentVariables['APPDATA']="$data\Roaming";$si.EnvironmentVariables['LOCALAPPDATA']="$data\Local"
 if($pipe){$si.RedirectStandardOutput=$true;$si.RedirectStandardInput=$true}
 return [Diagnostics.Process]::Start($si)
}
function Wait-Window($p,[string]$class,[int]$seconds,[scriptblock]$poke){
 $end=[DateTime]::UtcNow.AddSeconds($seconds);$next=[DateTime]::UtcNow
 while([DateTime]::UtcNow -lt $end){
  $p.Refresh();if($p.HasExited){throw "$($p.StartInfo.FileName) exited, code $($p.ExitCode)"}
  if($poke -and [DateTime]::UtcNow -ge $next){& $poke;$next=[DateTime]::UtcNow.AddSeconds(4)}
  Start-Sleep -Milliseconds 150
  $h=[AppCompare]::Find([uint32]$p.Id,$class);if($h -ne [IntPtr]::Zero){return $h}
 }
 throw "Window did not appear: $([AppCompare]::List([uint32]$p.Id))"
}
function Measure-Din([string]$folder,[string]$label){
 # Din reads a custom data folder from the registry before APPDATA; never run against the real one.
 if($customData){return [pscustomobject]@{'软件'='Din';'版本'=$label;'说明'='Din 设了自己的数据文件夹，为了不碰它，这一项跳过'}}
 $p=Start-App (Join-Path $here "$folder\din.exe") ''
 try{
  Start-Sleep -Seconds 10;if($p.HasExited){throw 'Din exited'}
  $idle=Mib $p
  $watch=[Diagnostics.Stopwatch]::StartNew()
  [void](Wait-Window $p 'Din.OverlayWindow' 20 {$script:watch=[Diagnostics.Stopwatch]::StartNew();[AppCompare]::Key(0x70)})
  Start-Sleep -Seconds 3;$shown=Mib $p
  for($i=0;$i -lt 8 -and [AppCompare]::Find([uint32]$p.Id,'Din.OverlayWindow') -ne [IntPtr]::Zero;$i++){[AppCompare]::Key(0x1B);Start-Sleep -Milliseconds 700}
  $closed=[AppCompare]::Find([uint32]$p.Id,'Din.OverlayWindow') -eq [IntPtr]::Zero
  Start-Sleep -Seconds 12
  return [pscustomobject]@{'软件'='Din';'版本'=$label;'启动后MB'=$idle;'截图时MB'=$shown;'截图后待机MB'=(Mib $p);'已关截图'=$closed;'图形模块'=(Mods $p)}
 }finally{if(-not $p.HasExited){Stop-Process -Id $p.Id -Force;[void]$p.WaitForExit(5000)}}
}
function Measure-Draw([string]$folder,[string]$label){
 $p=Start-App (Join-Path $here "$folder\draw_bench.exe") '' $true
 $v=@{};$cpu=0
 try{
  while($null -ne ($line=$p.StandardOutput.ReadLine())){if($line -eq 'ready'){break};$k,$x=$line -split '=',2;$v[$k]=$x}
  Start-Sleep -Milliseconds 500;$mb=Mib $p;$cpu=[Math]::Round($p.TotalProcessorTime.TotalSeconds,1)
  return [pscustomobject]@{'软件'='Din 画标注';'版本'=$label;'第一次画ms'=$v.first;'640x480 每帧ms（中位/95%）'=$v.small;'1920x1080'=$v.hd;'3840x2160'=$v.uhd;'处理器秒'=$cpu;'画完MB'=$mb;'图形模块'=(Mods $p)}
 }finally{if(-not $p.HasExited){Stop-Process -Id $p.Id -Force;[void]$p.WaitForExit(5000)}}
}
function Measure-Dction([string]$folder,[string]$label){
 $p=Start-App (Join-Path $here "$folder\dction.exe") '--preview'
 try{
  $h=Wait-Window $p 'DctionPreview' 30 $null
  Start-Sleep -Seconds 6;$shown=Mib $p
  foreach($s in @(@(1500,900),@(1000,700),@(1300,800))){[void][AppCompare]::SetWindowPos($h,[IntPtr]::Zero,60,60,$s[0],$s[1],0x14);Start-Sleep -Seconds 1}
  Start-Sleep -Seconds 3;$resized=Mib $p
  return [pscustomobject]@{'软件'='Dction';'版本'=$label;'打开后MB'=$shown;'改大小后MB'=$resized;'图形模块'=(Mods $p)}
 }finally{if(-not $p.HasExited){Stop-Process -Id $p.Id -Force;[void]$p.WaitForExit(5000)}}
}
$customData=[bool](Get-ItemProperty -Path 'HKCU:\Software\Din' -Name DataDir -ErrorAction SilentlyContinue).DataDir
$rows=@()
try{
 for($r=1;$r -le $Rounds;$r++){
  foreach($side in @(@('old','改动前'),@('new','改动后'))){
   Write-Host "第 $r/$Rounds 轮，$($side[1])，约 1 分钟，请别动鼠标键盘……"
   $rows+=Measure-Draw $side[0] $side[1];$rows+=Measure-Dction $side[0] $side[1];$rows+=Measure-Din $side[0] $side[1]
  }
 }
}finally{
 if($rows.Count){
  $gpu=(Get-CimInstance Win32_VideoController|ForEach-Object Name) -join ' / '
  $text=("显卡：{0}`r`n处理器：{1}`r`n系统：{2}`r`n`r`n" -f $gpu,(Get-CimInstance Win32_Processor|Select-Object -First 1 -ExpandProperty Name),[Environment]::OSVersion.Version)+((($rows|ForEach-Object{($_|Format-List|Out-String -Width 220).Trim()}) -join "`r`n`r`n"))+"`r`n"
  [IO.File]::WriteAllText($Output,$text,(New-Object Text.UTF8Encoding $true));Write-Host $text;Write-Host "结果已保存：$Output"
 }
 Start-Sleep -Seconds 1;Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
